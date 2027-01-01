use super::*;
use super::demand::Need;
use super::super::{ai::REVIEW_DAYS, freight::FreightState,
    organization_registration::{OrganizationGoodsUse, lifecycle::CivicState}};

// Called after the carrier's final opportunity to charge this day's fare.
// A lapsed offer is not a refusal and does not stop the next application.
fn unpaid_fare(day: i64, deadline: i64, request_exists: bool) -> (AllocationPhase, Option<String>) {
    if day >= deadline {
        (AllocationPhase::Failed, Some("授权届满，未支付追加款。设备与原运单保留".into()))
    } else if !request_exists {
        (AllocationPhase::Failed, Some("原续运请求已失效，未支付追加款".into()))
    } else {
        (AllocationPhase::Waiting, None)
    }
}

#[cfg(test)]
#[test]
fn equipment_fare_expires_without_stopping_requotes_or_reopening_paid_orders() -> io::Result<()> {
    let mut book = AllocationBook::default();
    let (org, key) = ("organization:mill", "reship:3:1:4");
    book.start(org, key.into(), 34);
    let mut book: AllocationBook = serde_json::from_str(&serde_json::to_string(&book)?)?;
    assert_eq!(book.active_fare_since(org, key, 1), Some(34));
    assert_eq!(unpaid_fare(35, 36, true), (AllocationPhase::Waiting, None));
    assert_eq!(unpaid_fare(35, 36, false).0, AllocationPhase::Failed);
    for day in [36, 80] {
        assert_eq!(unpaid_fare(day, 36, true).0, AllocationPhase::Failed);
    }
    let row = book.results.get_mut(&1).unwrap();
    (row.phase, row.note) = unpaid_fare(36, 36, true);
    assert!(!book.pending(org, key));
    assert!(!book.stopped(org, key));
    book.start(org, key.into(), 37);
    assert_eq!(book.active_fare_since(org, key, 1), None);
    assert_eq!(book.active_fare_since(org, key, 2), Some(37));
    book.finish_fare(org, key, 67, 4);
    assert_eq!(book.active_fare_since(org, key, 2), None);
    assert_eq!(book.results[&1].phase, AllocationPhase::Failed);
    assert_eq!(book.results[&2].phase, AllocationPhase::Completed);
    assert_eq!(book.policy(org, key).unwrap().last.as_ref().unwrap().spent, 4);
    Ok(())
}

impl AllocationBook {
    pub(in crate::formal_bootstrap) fn active_fare_since(&self, org: &str, item: &str, serial: u64) -> Option<i64> {
        if !item.starts_with("reship:") || self.policy(org, item)?.serial != serial { return None; }
        let row = self.results.get(&serial)?;
        (row.org == org && row.item == item && row.phase.active() && row.lot.is_none()).then_some(row.day)
    }

    // A daily freight review may find no departing service for this shop.
    // A paid lot instead follows its waybill, sales and outstanding bills.
    pub(in crate::formal_bootstrap) fn review_pending_trade(&mut self, day: i64) {
        let shops = self.live_serials().iter().filter_map(|serial| {
            let r = &self.results[serial];
            (r.phase.active() && r.lot.is_none() && r.item.starts_with("trade:"))
                .then(|| r.org.clone())
        }).collect::<std::collections::BTreeSet<_>>();
        for shop in shops {
            self.reviewed_shop(&shop, day);
        }
    }

    // Weekly and player-authored renewals settle in separate passes. The
    // second pass adds only its own quotes and invoices to today's account.
    pub(in crate::formal_bootstrap) fn observe_routes(&mut self, org:&str, key:&str, day:i64, bill:i64) {
        let (gap,paid) = self.policy(org,key).and_then(|p|p.last.as_ref()).filter(|q|q.day==day)
            .map_or((0,0), |q|(q.gap,q.spent));
        self.observe(org,key,day,gap.saturating_add(bill),paid,"分");
    }

    pub(in crate::formal_bootstrap) fn paid_route(&mut self, org:&str, key:&str, day:i64, bill:i64) {
        let paid = self.policy(org,key).and_then(|p|p.last.as_ref()).filter(|q|q.day==day)
            .map_or(0, |q|q.spent);
        self.record_payment(org,key,day,paid.saturating_add(bill));
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn allocation_serial(&self, org:&str, item:&str) -> Option<u64> {
        self.org_registry.allocation.policy(org,item).map(|p|p.serial).filter(|s| *s!=0)
    }

    fn propose_member_targets(&self,id:&str,items:&mut Vec<AllocationChange>) {
        use super::super::organization_registration::{CivicLegality,unions::UnionPhase};
        let legal=match self.civic_legality(id) {
            Some(status)=>status==CivicLegality::Legal,
            None=>self.labor_union(id).is_some_and(|u|u.phase==UnionPhase::Legal),
        };
        if !legal {return;}
        let untouched=|key|self.org_registry.allocation.policy(id,key).is_none();
        if !["civic_research_budget","reading_budget","rural_reading","foreign_reading","daily_reading","evening_classes","film_sessions","film_opening","film_exchange","film_series","film_location","disc_room","disc_hall","film_voice","research_dues"].into_iter().any(untouched) {return;}
        let Some((_,_,net))=self.civic_research_surplus(id) else {return};
        if !self.recent_civic_dues(id) {return;}
        let mut propose=|key:&str,upper:i64,minimum:i64| {
            if let Some(goal)=[Satisfaction::Low,Satisfaction::Medium,Satisfaction::High,Satisfaction::Full]
                .into_iter().find(|goal|goal.limit(upper)>=minimum) {
                items.push(AllocationChange::Target(key.into(),Some(goal)));
            }
        };
        if let Some(cost)=self.proposed_civic_research_cost(id) {
            let can_raise=self.member_research_eligible(id);
            if untouched("civic_research_budget") {
                if net>=cost {propose("civic_research_budget",net,cost);}
                else if can_raise {propose("civic_research_budget",cost,cost);}
            }
            if untouched("research_dues") && can_raise
                && self.civic_research_limit(id,net).is_some_and(|limit|limit<cost) {
                propose("research_dues",cost,cost);
            }
        }
        if net<=0 {return;}
        if untouched("reading_budget") {
            if let Some(price)=self.local_reading_quote(id) {propose("reading_budget",net,price);}
        }
        if untouched("rural_reading") {
            if let Some(price)=self.rural_quote(id) {propose("rural_reading",net,price);}
        }
        if untouched("foreign_reading") && self.daily_room(id)>0 {
            if let Some(price)=self.foreign_reading_quote(id) {propose("foreign_reading",self.daily_room(id),price);}
        }
        if untouched("daily_reading") {
            if let Some(price)=self.daily_reading_quote(id) {propose("daily_reading",self.daily_room(id),price);}
        }
        if untouched("disc_room") && untouched("disc_hall"){
            if let Some((key,cost))=self.disc_bid(id){propose(key,net,cost);}
        }
        if untouched("film_voice"){
            if let Some((cap,cost))=self.voice_bid(id){propose("film_voice",cap,cost);}
        }
        if untouched("film_location") {
            if let Some(price)=self.field_film_quote(id){propose("film_location",self.exchange_cap(id).unwrap_or(0),price);}
        }
        if untouched("film_series") {
            if let Some(price)=self.repeat_film_bid(id){propose("film_series",self.exchange_cap(id).unwrap_or(0),price);}
        }
        if untouched("film_exchange") && self.approved_member_target(id,"film_sessions").is_some() {
            if let Some(price)=self.studio_bid(id){propose("film_exchange",self.film_cap(id).unwrap_or(0),price);}
        }
        if untouched("film_opening") && self.approved_member_target(id,"film_sessions").is_some()
            && self.film_opening_candidate(id){propose("film_opening",1,1);}
        if untouched("film_sessions") {
            if let Some(price)=self.film_plan_price(id){propose("film_sessions",net,price);}
        }
        if untouched("evening_classes") {
            if let Some(copies)=self.proposed_teaching_copies(id) {propose("evening_classes",copies,1);}
        }
    }

    pub(in crate::formal_bootstrap) fn allocation_agenda(&self, row:&Org) -> Vec<AllocationChange> {
        let book = &self.org_registry.allocation;
        let org = row.id().as_str();
        let mut items = self.kit_agenda(row);
        items.extend(self.interruption_agenda(row));
        self.propose_member_targets(org,&mut items);
        let Some(policies) = book.policies.get(org) else { return items };
        if row.kind()==Kind::Enterprise && policies.keys().any(|k|k.starts_with("reship:"))
            && !self.player_directs(org) && self.organization_operating(org) {
            for lot in self.allocation_lots() {
                let Some((key,cap,extra,day))=self.operated_offer(lot,org) else {continue;};
                if !book.pending(org,&key) && !book.stopped(org,&key) && day+1>=self.clock.current_day()
                    && extra>0 && extra<=cap && self.ledger.default_account(lot.owner()).is_some_and(|a|a.available>=extra) {
                    items.push(AllocationChange::Start(key));
                }
            }
        }
        let day = self.clock.current_day();
        let eligible = |p:&Policy| p.last.as_ref().is_some_and(|v| v.gap>0 && day-v.day <= REVIEW_DAYS)
            && !p.stopped && p.priority.is_none() && p.player_target.is_none()
            && p.charter_target.is_none() && p.share.is_none();
        // Only a competition for the same budget can be relieved by a
        // priority motion. Do not invent a proposal for an empty treasury.
        let group = |k:&str| match k {
            "housing"|"services"|"rations" => 0,
            "small_arms"|"ammunition"|"paper" if row.kind().is_government()=>0,
            "office"|"activity" => 1,
            "consumables"|"upkeep" => 2,
            "production" => 5,
            "working_credit"|"investment_credit" => 6,
            _ if k.starts_with("trade:") => 3,
            _ => 4,
        };
        let mut shortfalls = policies.iter().filter(|(_,p)|eligible(p)).filter_map(|(key,p)| {
            let last = p.last.as_ref()?;
            let missing = last.gap - last.spent;
            if missing <= 0 || !policies.iter().any(|(other,x)| other != key && group(other)==group(key)
                && eligible(x) && x.last.as_ref().is_some_and(|v| v.day==last.day && v.spent>0)) {
                return None;
            }
            Some((key, i128::from(missing)*10_000/i128::from(last.gap)))
        }).collect::<Vec<_>>();
        // Preserve the old largest-gap and deterministic tie order. The
        // council skips subjects already on its docket or in cooling-off.
        shortfalls.sort_unstable_by(|(a, x), (b, y)| y.cmp(x).then_with(|| b.cmp(a)));
        items.extend(shortfalls.into_iter()
            .map(|(item, _)| AllocationChange::Priority(item.clone(), Priority::First)));
        items
    }

    pub(in crate::formal_bootstrap) fn check_allocation(&self, org: &str, change: &AllocationChange) -> io::Result<()> {
        self.check_allocation_request(org,change)?;
        if matches!(change,AllocationChange::Start(item) if !item.starts_with("reship:")) && self.allocation_room(org)==0 {
            return Err(invalid("尚无空余执行名额"));
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn check_allocation_request(&self, org:&str, change:&AllocationChange) -> io::Result<()> {
        self.check_allocation_at(org, change, false)
    }

    pub(in crate::formal_bootstrap) fn check_allocation_at(&self, org:&str, change:&AllocationChange, ballot:bool) -> io::Result<()> {
        let row = self.org_registry.live(&OrgId::new(org)?)?;
        let project = self.projects(row).into_iter().find(|p| p.key == change.item())
            .ok_or_else(|| invalid("本组织无此职能或项目已结束"))?;
        let book = &self.org_registry.allocation;
        if matches!(change, AllocationChange::KitExecution { .. }) {
            return self.check_interruption(org, change, ballot);
        }
        if let AllocationChange::Kit(_, hold, revision, automatic) = change {
            return self.check_kit_change(org, change.item(), hold, *revision, *automatic);
        }
        if matches!(project.key.as_str(),"civic_research_budget"|"reading_budget"|"rural_reading"|"foreign_reading"|"daily_reading"|"daily_publication"|"evening_classes"|"film_sessions"|"film_opening"|"film_exchange"|"film_series"|"film_location"|"disc_room"|"disc_hall"|"film_voice"|"research_dues") && !matches!(change,
            AllocationChange::Target(..)|AllocationChange::Stop(_)|AllocationChange::Resume(_)) {
            return Err(invalid("专项经费须核准明确比例；经费授权本身不是项目"));
        }
        if project.key=="engineering_class" && !matches!(change,
            AllocationChange::Start(_)|AllocationChange::Stop(_)|AllocationChange::Resume(_)) {
            return Err(invalid("公费扩招只受理一班启动及停复令，仍受住房卫生学务总额限制"));
        }
        if project.key=="research_dues" && matches!(change,AllocationChange::Target(_,Some(_))|AllocationChange::Resume(_))
            && (!self.member_research_eligible(org) || self.proposed_civic_research_cost(org).is_none()
                || self.civic_research_limit(org,1).is_none()) {
            return Err(invalid("研究筹资须有在行会费、上期缴印凭据、研究预算和可办课题"));
        }
        if project.key.starts_with("reship:") && matches!(change,AllocationChange::Target(..)|AllocationChange::Share(..)) {
            return Err(invalid("追加运费只能按原货批报价核定，不能拆付"));
        }
        if project.external.is_some() {
            if project.key.starts_with("security:") {return Err(invalid("治安派遣已预付，七日勤务期内保留原合同。"));}
            if project.key.starts_with("corridor:") {return Err(invalid("已签工程须依原合同履约，预付工料和冻结工资不变"));}
            if project.key.starts_with("municipality:") {
                return if matches!(change,AllocationChange::Stop(_)) {Ok(())}
                    else {Err(invalid("本期工程已签约。后续经费由公共服务目标和章程控制"))};
            }
            if matches!(change, AllocationChange::Stop(_)) && project.key.starts_with("construction:") {
                return Ok(());
            }
            if row.kind() == Kind::MilitaryUnit && matches!(change, AllocationChange::Stop(_))
                && self.can_release_depot_assignment(org, &project.key) {
                return Ok(());
            }
            if !matches!(change, AllocationChange::Priority(..) | AllocationChange::Share(..) | AllocationChange::Target(..))
                || matches!(project.key.as_str(), "equipment" | "research") || project.key.starts_with("equipment:")
                || project.key.starts_with("construction:") {
                return Err(invalid("已有合同仍在执行，须先履行或依原合同有效终止"));
            }
        }
        match change {
            AllocationChange::Share(_,Some(0)) => Err(invalid("分配权重必须为正整数")),
            AllocationChange::Start(item) => {
                if book.current(org,item).is_some_and(|r|r.phase.active()) { return Err(invalid("项目已启动")); }
                match self.execution_need(row,item) {
                    Need::Absent => return Err(invalid("当前没有可执行的实际需求，未占用名额")),
                    Need::Covered => return Err(invalid("已有投入已达目标，无需再次启动")),
                    Need::Open => {}
                }
                if book.serial == u64::MAX { return Err(invalid("项目编号耗尽")); }
                Ok(())
            }
            AllocationChange::Stop(item) if book.stopped(org,item) => Err(invalid("项目已终止")),
            AllocationChange::Resume(item) if !book.stopped(org,item)
                || item.starts_with("reship:") => Err(invalid("没有可恢复的日常业务")),
            AllocationChange::Stop(item) if book.current(org,item).is_some_and(|r|r.phase.active() && r.lot.is_some())
                =>Err(invalid("已付货批须按原运单完成清算")),
            _ => Ok(())
        }
    }

    pub(in crate::formal_bootstrap) fn apply_allocation(&mut self, org: &str, change: AllocationChange) -> io::Result<()> {
        self.apply_allocation_change(org,change,false)
    }

    pub(in crate::formal_bootstrap) fn apply_player_allocation(&mut self, org: &str, change: AllocationChange) -> io::Result<()> {
        self.apply_allocation_change(org,change,true)
    }

    fn apply_allocation_change(&mut self, org: &str, change: AllocationChange, player: bool) -> io::Result<()> {
        if player && change.item()=="research_dues" && !matches!(change,AllocationChange::Stop(_)) {
            return Err(invalid("征用会员会费须经会员表决"));
        }
        self.check_allocation(org,&change)?;
        if matches!(change, AllocationChange::KitExecution { .. }) {
            if player { return Err(invalid("待件终止与恢复须另案集体表决")); }
            return self.enact_interruption(org, &change);
        }
        if let AllocationChange::Stop(id) = &change {
            if id.starts_with("municipality:") {return self.terminate_municipal_works(org,id);}
            if self.armies().contains_key(org) { self.release_depot_assignment(org, id); }
            if id.starts_with("construction:") {
                let phase = self.construction_records().find(|r| &r.project.id == id)
                    .ok_or_else(|| invalid("建设合同已结束"))?.phase();
                self.change_organization_construction(org,id,phase,ConstructionPhase::Cancelled)?;
                return Ok(());
            }
        }
        let book = &mut self.org_registry.allocation;
        match change {
            AllocationChange::KitExecution { .. } => unreachable!(),
            AllocationChange::Kit(_, hold, _, automatic) => {
                book.record_custody(hold, self.clock.current_day(), automatic);
            }
            AllocationChange::Priority(item,tier) => book.entry(org,&item).priority = Some(tier),
            AllocationChange::Share(item,weight) => book.entry(org,&item).share = weight,
            AllocationChange::Target(item,target) => {
                let p = book.entry(org,&item);
                if player { p.player_target = target; } else { p.charter_target = target; }
            }
            AllocationChange::Start(item) => {
                book.start(org,item,self.clock.current_day());
            }
            // Reopening a channel must not book a slot, reuse a terminated
            // project's number, reset the player's cap or fabricate a demand.
            AllocationChange::Resume(item) => book.entry(org,&item).stopped = false,
            AllocationChange::Stop(item) => {
                let policy = book.entry(org,&item);
                policy.stopped = true;
                let serial = policy.serial;
                if let Some(r) = book.results.get_mut(&serial).filter(|r| r.phase.active()) {
                    r.phase = AllocationPhase::Terminated;
                }
                if item == "services" { self.revoke_avenue_grant(org); }
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn allocation_phase(&self, org:&str, item:&str, serial:u64) -> Option<AllocationPhase> {
        let row = self.org_registry.allocation.results.get(&serial)?;
        (row.org == org && row.item == item).then_some(row.phase)
    }

    // Unlike rifles and rounds, field sets have no periodic treasury market.
    // A completed shift review can find no eligible factory at all.
    pub(in crate::formal_bootstrap) fn review_unquoted_field_sets(&mut self,day:i64) {
        let book=&self.org_registry.allocation;
        let owners=book.live_serials().iter().filter_map(|serial| {
            let r=&book.results[serial];
            if r.item!="machinery" || !r.phase.active() || r.lot.is_some()
                || r.unanswered.is_some_and(|(_,last)|last==day)
                || book.stopped(&r.org,&r.item) || self.arms_inbound(&r.org,&r.item)>0 {
                return None;
            }
            let row=self.org_registry.reporting_row(&r.org)?;
            (row.kind().is_government() && self.execution_need(row,&r.item)==Need::Open)
                .then(||r.org.clone())
        }).collect::<Vec<_>>();
        for owner in owners {
            self.org_registry.allocation.reviewed(&owner,"machinery",day);
        }
    }

    pub(in crate::formal_bootstrap) fn advance_allocations(&mut self) -> io::Result<()> {
        let day = self.clock.current_day();
        self.resume_equipment_shipments()?;
        self.observe_kit_interruptions();
        self.review_mutual_dues(day)?;
        let mut subscribers = self.association_subscribers(day);
        let due: Vec<_> = self.ledger.organization_fund_ids().filter(|id| {
            let book = &self.org_registry.allocation;
            (i64::from(crate::formal_population::ethos::regional_review_slot(id)) == (day-1).rem_euclid(REVIEW_DAYS)
                || book.pending(id,"office") || book.pending(id,"activity"))
                && self.paper_eligible(id)
        }).map(str::to_owned).collect();
        for id in due {
            if let Some(roll) = subscribers.remove(&id) {
                self.collect_association_subscription(&id, day, &roll)?;
            }
            self.purchase_association_supplies(&id, day)?;
            self.post_printed_issues(&id,day);
        }
        // Keep scheduled reviews and already pending orders first. Only
        // revisit other eligible societies at a stocked seat, once per day.
        for (id,roll) in subscribers {
            if !self.paper_eligible(&id) || self.quote_organization_goods(&id,"paper",1).is_err() {continue;}
            self.collect_association_subscription(&id,day,&roll)?;
            if self.organization_fund(&id).is_some_and(|f| f.available>0) {
                self.purchase_association_supplies(&id,day)?;
                self.post_printed_issues(&id,day);
            }
        }
        let unfunded=self.org_registry.allocation.policies.iter().filter(|(id,items)|
            (items.contains_key("office") || items.contains_key("activity"))
                && i64::from(crate::formal_population::ethos::regional_review_slot(id))==(day-1).rem_euclid(REVIEW_DAYS)
                && self.organization_fund(id).is_none() && self.paper_eligible(id))
            .map(|(id,_)|id.clone()).collect::<Vec<_>>();
        for id in unfunded {self.post_printed_issues(&id,day);}
        let mut updates = Vec::new();
        self.close_ration_tickets();
        let mut expired_fares = Vec::new();
        let book=&self.org_registry.allocation;
        for &serial in book.live_serials() {
            let r=&book.results[&serial];
            if !r.phase.active() { continue; }
            let mut note=None;
            let phase = if r.item=="rations" && book.ration_signed(&r.org) {
                AllocationPhase::Waiting
            } else if let Some(lot) = r.lot {
                match self.allocation_lot(lot) {
                    Some(_) if self.unpaid_cargo_bill(lot) => AllocationPhase::Waiting,
                    Some(l) if l.diverted_sale(self.transport.network()).is_some() => {
                        let net=l.diverted_sale(self.transport.network()).unwrap();
                        note=Some(format!("原运单中断，货物在实停地出售，结算净额 {net} 分"));
                        AllocationPhase::Failed
                    }
                    Some(l) if matches!(l.state, FreightState::Sold { .. }) => AllocationPhase::Completed,
                    Some(l) if l.is_open_merchandise() => AllocationPhase::Waiting,
                    Some(l) => {
                        note=Some(format!("货批耗尽，扣除部分回款与保险赔付后损失 {} 分",l.lost_lot_cost(&self.ledger)));
                        AllocationPhase::Failed
                    }
                    None => {
                        note=Some("货批已失效".into());
                        AllocationPhase::Failed
                    }
                }
            } else if r.item.starts_with("reship:") {
                let id = OrgId::new(&r.org)?;
                let (motion, deadline) = self.equipment_fare_authority(&id, &r.item, serial)
                    .ok_or_else(|| invalid("设备追加运费与授权流水不符"))?;
                if day >= deadline {
                    if let Some(n) = motion { expired_fares.push((id, n)); }
                }
                let (phase, reason) = unpaid_fare(day, deadline, self.equipment_request_exists(&r.org, &r.item));
                note = reason;
                phase
            } else if self.active_supply_commitment(&r.org,&r.item) {
                AllocationPhase::Waiting
            } else if let Some(reason) = self.field_shortfall(r, day) {
                note = Some(reason);
                AllocationPhase::Failed
            } else if self.org_registry.live(&OrgId::new(&r.org)?).is_err()
                || self.civic_state(&r.org) == Some(CivicState::Dissolved)
                || self.political_successor(&r.org).is_some() {
                note=Some("原执行主体已失效，已发生成本仍按实入账".into());
                AllocationPhase::Failed
            } else {
                let org=self.org_registry.get(&OrgId::new(&r.org)?)?;
                match self.execution_need(org,&r.item) {
                    Need::Open if r.unsuccessful_reviews(day) => {
                        note=Some("连续两个四周周期未取得可执行的报价或资金，未签约部分失败，未新增损失".into());
                        AllocationPhase::Failed
                    }
                    Need::Open => AllocationPhase::Waiting,
                    Need::Covered => AllocationPhase::Completed,
                    Need::Absent => {
                        note=Some("实际需求或执行条件已消失，已交付部分保留原账".into());
                        AllocationPhase::Failed
                    }
                }
            };
            if phase != r.phase { updates.push((serial,phase,note)); }
        }
        for (serial,phase,note) in updates {
            let row=self.org_registry.allocation.results.get_mut(&serial).unwrap();
            row.phase=phase;
            row.note=note;
        }
        self.org_registry.allocation.forget_closed_serials();
        for (id, n) in expired_fares { self.expire_fare_motion(&id, n)?; }
        if day.rem_euclid(REVIEW_DAYS)==0 {self.trim_allocation_history()?;}
        Ok(())
    }

    fn association_supply_batch(&self, id: &str, day: i64)
        -> (Vec<(&'static str, OrganizationGoodsUse, i64, i64)>, Vec<i64>, Vec<Claim<'static>>) {
        // Simulation assumption: per four-week session, one 5 g office
        // sheet and a 10 g meeting handout per member, converted by catalogue
        // mass. Already issued paper, including direct purchases, counts once.
        let items = [("office",OrganizationGoodsUse::Office),("activity",OrganizationGoodsUse::Activity)];
        let mut offers = Vec::new();
        for (key,usage) in items {
            // Only discretionary new handouts are deferred. Issued stock and reservations stay intact.
            if key == "activity" && self.technology_known_by(id, "member_audits", day)
                && self.disputed_civic_budget(id) > 0 { continue; }
            let (target,issued,settled)=self.association_paper_need(id,key,day);
            let gap = (target-issued).max(0);
            if gap == 0 || settled || self.org_registry.allocation.stopped(id,key) { continue; }
            let Ok(quote) = self.quote_organization_goods(id,"paper",1) else { continue };
            let cap = crate::formal_household::demand::precise_expense(gap as u64,quote.unit_price_ticks as u64);
            offers.push((key,usage,gap,cap.min(MAX_AMOUNT as u64) as i64));
        }
        // Both issues consume the very same shelf. Allocate its finite
        // physical stock first so loop order cannot defeat priority.
        let quantities=offers.iter().map(|(key,_,q,_)|Claim::new(key,*q)).collect::<Vec<_>>();
        let mut supply=0i64;
        let mut upper=quantities.iter().map(|q|q.gap).fold(0i64,i64::saturating_add).min(MAX_AMOUNT);
        while supply<upper {
            let n=supply+(upper-supply+1)/2;
            if self.quote_organization_goods(id,"paper",n).is_ok() {supply=n;} else {upper=n-1;}
        }
        let quantities=self.org_registry.allocation.split(id,supply,&quantities);
        let claims = offers.iter().zip(&quantities).map(|((k,_,_,n),&q)|
            Claim::new(k,*n).offered(self.quote_organization_goods(id,"paper",q).map_or(0,|o|o.amount_centimes)))
            .collect::<Vec<_>>();
        (offers, quantities, claims)
    }

    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn association_invoice_gap(&self, id: &str, day: i64) -> i64 {
        self.association_invoice_claims(id,day).0
    }

    pub(in crate::formal_bootstrap) fn association_invoice_claims(&self, id:&str, day:i64) -> (i64,Vec<Claim<'static>>) {
        if !self.paper_eligible(id) {return (0,Vec::new());}
        let Some(fund) = self.organization_fund(id) else { return (0,Vec::new()); };
        let (_, _, claims) = self.association_supply_batch(id, day);
        let cost = self.org_registry.allocation.split(id, MAX_AMOUNT, &claims)
            .into_iter().fold(0i64, i64::saturating_add);
        // Earmarked cash still belongs to this fund and is not a second liability.
        (cost.saturating_sub(fund.cash).max(0),claims)
    }

    pub(super) fn purchase_association_supplies(&mut self,id:&str,day:i64) -> io::Result<()> {
        self.org_registry.allocation.reviewed(id,"office",day);
        self.org_registry.allocation.reviewed(id,"activity",day);
        let Some(fund) = self.organization_fund(id) else { return Ok(()) };
        let budget = fund.available;
        if budget <= 0 {return Ok(());}
        let (offers, quantities, claims) = self.association_supply_batch(id, day);
        let grants = self.org_registry.allocation.split(id,budget,&claims);
        for (((key,usage,gap,_),cap),quantity) in offers.into_iter().zip(grants).zip(quantities) {
            let mut low = 0i64;
            let mut high = quantity;
            while low < high {
                let mid = low + (high - low + 1)/2;
                if self.quote_organization_goods(id,"paper",mid).is_ok_and(|q| q.amount_centimes <= cap) {
                    low = mid;
                } else { high = mid - 1; }
            }
            if low > 0 {
                let quote = self.quote_organization_goods(id,"paper",low)?;
                self.settle_allocated_goods(quote,usage)?;
                self.post_printed_issues(id,day);
            }
            self.org_registry.allocation.observe(id,key,day,gap,low,"千分单位");
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn validate_allocations(&self) -> io::Result<()> {
        let book = &self.org_registry.allocation;
        let day = self.clock.current_day();
        let bad = || invalid("invalid saved allocation mandate or execution reference");
        if book.serial.checked_sub(book.removed) != Some(book.results.len() as u64)
            || book.results.keys().next_back().copied().unwrap_or(0) != book.serial { return Err(bad()); }
        self.validate_closed_works()?;
        self.validate_equipment_supplements()?;
        self.validate_kit_custody()?;
        self.validate_interruptions()?;
        for node in self.macro_economy.local.values() {
            for works in node.town_works.values() {
                for payer in works.sponsor.iter().flatten() {
                    if !self.civic_payer(self.org_registry.get(&OrgId::new(payer)?)?) {return Err(bad());}
                }
            }
        }
        let mut printed=BTreeMap::new();
        for (id,key,n) in self.preprinted_issues() {
            *printed.entry((id,key)).or_insert(0i128)+=i128::from(n);
        }
        for (id,items) in &book.policies {
            self.org_registry.get(&OrgId::new(id)?)?;
            for (key,p) in items {
                if !p.credit_due.is_empty() {
                    let Some(last) = p.last.as_ref() else { return Err(bad()); };
                    let mut rest = 0i128;
                    for (borrower, &amount) in &p.credit_due {
                        if borrower == id || !(1..=crate::formal_ledger::MAX_AMOUNT).contains(&amount) { return Err(bad()); }
                        self.org_registry.get(&OrgId::new(borrower)?)?;
                        rest += i128::from(amount);
                    }
                    if !matches!(key.as_str(), "working_credit" | "investment_credit")
                        || last.unit != "分" || rest > i128::from(last.gap) - i128::from(last.spent)
                        || book.current(id,key).is_some_and(|r| r.phase.active()
                            && r.remaining.map(i128::from) != Some(rest)) { return Err(bad()); }
                }
                let recognized=key=="engineering_class" && self.org_registry.get(&OrgId::new(id)?)?.kind().is_government()
                    && p.share.is_none() && p.priority.is_none() && p.player_target.is_none() && p.charter_target.is_none()
                    || key=="rations" && self.org_registry.get(&OrgId::new(id)?)?.kind()==Kind::CentralGovernment
                    || matches!(key.as_str(),"paper"|"housing"|"services"|"working_credit"|"investment_credit"
                    |"production"|"consumables"|"upkeep"|"office"|"activity")
                    || key.starts_with("reship:") && p.share.is_none() && p.player_target.is_none() && p.charter_target.is_none()
                        && (!book.pending(id,key) || self.equipment_request_exists(id,key))
                    || super::super::army::MILITARY_GOODS.contains(&key.as_str())
                    || key.strip_prefix("trade:").is_some_and(|g|self.macro_economy.commodity_info(g).is_some());
                // A dissolved or merged member body is absent from the live
                // directory. Its genuine retired fund may retain its old vote;
                // it can never pass the live payout check or impart a mandate.
                let research_budget=matches!(key.as_str(),"civic_research_budget"|"reading_budget"|"rural_reading"|"foreign_reading"|"daily_reading"|"daily_publication"|"evening_classes"|"film_sessions"|"film_opening"|"film_exchange"|"film_series"|"film_location"|"disc_room"|"disc_hall"|"film_voice"|"research_dues")
                    && (self.organization(id).is_some_and(|o|o.kind.accepts_members())
                        || self.civic_retired(id) && self.organization_fund(id).is_some())
                    && p.priority.is_none() && p.share.is_none() && p.serial==0
                    && p.last.is_none() && p.served_on.is_none() && p.printed.is_none()
                    && p.ration.is_none() && p.ration_wait.is_none() && p.credit_due.is_empty()
                    && p.shift_fraction.is_none();
                if key=="research_dues" && (p.player_target.is_some() || !self.valid_research_dues_policy(id,p.charter_target))
                    || !(recognized || research_budget) || p.share == Some(0) || !self.valid_ration_receipt(id,key,p)
                    || p.shift_fraction.is_some_and(|fractions| key != "consumables"
                        || fractions.iter().any(|f| *f >= 100 || *f % 25 != 0))
                    || p.printed.is_some_and(|s| !matches!(key.as_str(),"office"|"activity")
                        || !s.valid(day,self.paper_pack(),printed.remove(&(id.as_str(),key.as_str())).unwrap_or(0)))
                    || p.served_on.is_some_and(|d| !(0..=day).contains(&d) || p.last.as_ref().is_none_or(|o| o.day<d))
                    || p.serial != 0 && self.allocation_phase(id,key,p.serial).is_none()
                    || p.stopped && book.pending(id,key)
                    || p.last.as_ref().is_some_and(|v| !(0..=day).contains(&v.day) || v.spent < 0
                        || v.gap < 0 || v.spent > v.gap || v.unit.is_empty()) { return Err(bad()); }
            }
        }
        if !printed.is_empty() {return Err(bad());}
        for (&serial,r) in &book.results {
            let p = book.policy(&r.org,&r.item).ok_or_else(bad)?;
            if !(1..=book.serial).contains(&serial) || !(0..=day).contains(&r.day)
                || p.serial<serial
                || r.remaining.is_some_and(|n|n<0 || n==0 && r.phase.active())
                || r.unanswered.is_some_and(|(a,b)|a<r.day || b<a || b>day)
                || r.note.as_ref().is_some_and(|s|s.is_empty() || s.len()>512 || r.phase.active())
                || r.phase == AllocationPhase::Idle || r.phase.active() && (p.serial != serial || p.stopped)
                || r.lot.is_some_and(|lot| !r.item.starts_with("trade:") || r.phase.active()
                    && self.allocation_lot(lot).is_none_or(|l| self.organization(&r.org)
                        .and_then(|o| o.firm.as_deref()) != Some(l.owner()) || r.item != format!("trade:{}",l.good))) {
                return Err(bad());
            }
        }
        Ok(())
    }
}
