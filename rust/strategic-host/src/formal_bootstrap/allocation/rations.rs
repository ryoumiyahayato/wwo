use super::*;

const KEY: &str = "rations";

#[derive(Clone,Copy,Serialize,Deserialize)]
pub(in crate::formal_bootstrap) enum RationWait { Budget, Quote, Grant, Minimum }

impl RationWait {
    fn label(self)->&'static str {
        match self {
            Self::Budget=>"财政保留后未取得本期口粮额度",
            Self::Quote=>"无可在限额内成交的本地余粮或异地运单",
            Self::Grant=>"同批分配未获经费",
            Self::Minimum=>"分配后余款或复核运力不足以成交",
        }
    }
}

// The receipt points to the actual shipment. It never credits an inventory.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RationReceipt {
    serial: u64,
    local_cost: i128,
    local_kg: i128,
    freight: Vec<(String, String)>, // receiving warehouse, waybill
    delivered: f64,
    settled_cost: i128,
    failed: usize,
}

impl AllocationBook {
    pub(in crate::formal_bootstrap) fn ration_wait(&mut self, owner:&str, day:i64, reason:RationWait) {
        self.entry(owner,KEY).ration_wait=Some((day,reason));
    }
    pub(in crate::formal_bootstrap) fn ration_signed(&self, owner: &str) -> bool {
        self.pending(owner, KEY) && self.policy(owner, KEY).is_some_and(|p|
            p.ration.as_ref().is_some_and(|r| r.serial == p.serial && !r.freight.is_empty()))
    }

    pub(super) fn extra_ration_slots(&self,owner:&str) -> usize {
        self.policy(owner,KEY).and_then(|p|p.ration.as_ref()).map_or(0,|r|r.freight.len().saturating_sub(1))
    }

    pub(in crate::formal_bootstrap) fn can_issue_rations(&self) -> bool { self.serial < u64::MAX }

    pub(in crate::formal_bootstrap) fn post_rations(&mut self, owner: &str, day: i64,
        gap: i64, local_kg: i64, local_cost: i64, dispatched:i64, freight: Vec<(String,String)>) {
        if !self.pending(owner, KEY) { self.start(owner, KEY.into(), day); }
        let p = self.entry(owner, KEY);
        let serial = p.serial;
        p.served_on = Some(day);
        p.ration_wait = None;
        p.last = Some(Observation { day, gap, spent:local_kg+dispatched, unit:"千克".into() });
        let mut receipt = p.ration.take().filter(|r|r.serial==serial).unwrap_or_else(|| Box::new(
            RationReceipt { serial, local_cost:0, local_kg:0, freight:vec![], delivered:0., settled_cost:0, failed:0 }));
        receipt.local_cost += i128::from(local_cost);
        receipt.local_kg += i128::from(local_kg);
        receipt.freight.extend(freight);
        let signed = !receipt.freight.is_empty();
        p.ration = Some(receipt);
        let r = self.results.get_mut(&serial).unwrap();
        r.unanswered = None;
        r.phase = if signed { AllocationPhase::Waiting } else { AllocationPhase::Completed };
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn close_ration_tickets(&mut self) {
        let book=&self.org_registry.allocation;
        let owners=book.live_serials().iter().filter_map(|n| {
            let row=&book.results[n];
            (row.item==KEY && book.ration_signed(&row.org)).then(||row.org.clone())
        }).collect::<Vec<_>>();
        if owners.is_empty() {return;}
        let active=self.macro_economy.shipment_rows()
            .filter(|s|!s.relief_in_custody() && matches!(s.settlement(),crate::formal_macro::SettlementMode::Relief(_)))
            .map(|s|s.id.clone()).collect::<std::collections::BTreeSet<_>>();
        for owner in owners {
            let mut r=self.org_registry.allocation.entry(&owner,KEY).ration.take().unwrap();
            for (center,id) in std::mem::take(&mut r.freight) {
                if active.contains(&id) {r.freight.push((center,id));continue;}
                let entry=self.relief_freight(&owner,&center).find(|(s,_,_)|s.id==id);
                match entry {
                    Some((s,true,cost)) if s.carriage.as_ref().is_some_and(|c|!c.returning) && s.received_units()>0.=>{
                        r.delivered+=s.received_units();
                        r.settled_cost+=i128::from(cost);
                    }
                    _=>r.failed+=1,
                }
            }
            if r.freight.is_empty() {
                let row=self.org_registry.allocation.results.get_mut(&r.serial).unwrap();
                row.phase=if r.failed>0 {AllocationPhase::Failed} else {AllocationPhase::Completed};
                row.note=Some(format!("异地实收 {:.3} 千克，未送达 {} 批。已入仓公粮保留",r.delivered*1000.,r.failed));
            }
            self.org_registry.allocation.entry(&owner,KEY).ration=Some(r);
        }
    }

    pub(super) fn valid_ration_receipt(&self, owner:&str, key:&str, p:&Policy) -> bool {
        if p.ration_wait.is_some_and(|(day,_)|key!=KEY || !(0..=self.clock.current_day()).contains(&day)) {return false;}
        let Some(r) = &p.ration else { return key!=KEY || p.served_on.is_none() };
        let upper=i128::from(MAX_AMOUNT)*(1+i128::from(self.clock.current_day()/super::super::ai::REVIEW_DAYS));
        if key != KEY || r.serial == 0 || r.serial > p.serial || !(0..=upper).contains(&r.local_cost)
            || r.local_kg < 0 || (r.local_kg == 0) != (r.local_cost == 0) || p.served_on.is_none() { return false; }
        if !r.delivered.is_finite() || r.delivered<0. || !(0..=upper).contains(&r.settled_cost) {return false;}
        let active=self.macro_economy.shipment_rows().filter(|s|
            !s.relief_in_custody() && matches!(s.settlement(),crate::formal_macro::SettlementMode::Relief(t) if t.owner==owner)).count();
        if active!=r.freight.len() {return false;}
        if r.freight.is_empty() {return r.local_kg>0 || r.delivered>0. || r.failed>0;}
        let mut ids=std::collections::BTreeSet::new();
        self.org_registry.allocation.ration_signed(owner) && r.freight.iter().all(|(center,id)|
            ids.insert(id) && self.relief_freight(owner,center).any(|(s,arrived,_)|
                s.id==*id && !arrived && !s.relief_in_custody() && s.dispatch_hour/24<=p.served_on.unwrap()))
    }

    pub(super) fn ration_details(&self, owner:&str) -> String {
        let book=&self.org_registry.allocation;
        let currency=self.organization_currency(owner);
        let mut text=String::from("四周核拨，公粮最多用储备预算的四分之一。先留居民用粮，再按缺口采购");
        let stock=self.ration_centers(owner).iter().filter_map(|c|self.macro_economy.local.get(c))
            .flat_map(|m|m.relief_food.values()).sum::<f64>();
        text.push_str(&format!("。辖区公仓 {:.3} 千克（含冬储和待领）",stock*1000.));
        if let Some((day,reason))=book.policy(owner,KEY).and_then(|p|p.ration_wait) {
            text.push_str(&format!("。{}评审：{}",super::super::council::meeting_date(day),reason.label()));
        }
        if let Some(r)=book.policy(owner,KEY).and_then(|p|p.ration.as_ref()) {
            text.push_str(&format!("。第 {} 号累计本地入仓 {} 千克，实付 {}",r.serial,r.local_kg,currency.ledger_amount(r.local_cost)));
            if r.delivered>0. || r.failed>0 {
                text.push_str(&format!("。异地实收 {:.3} 千克，送达净支出 {}，未送达 {} 批",
                    r.delivered*1000.,currency.ledger_amount(r.settled_cost),r.failed));
            }
            for (center,id) in &r.freight {
                if let Some((s,arrived,cost))=self.relief_freight(owner,center).find(|(s,_,_)| s.id==*id) {
                    if let Some(c)=&s.carriage {
                        let frozen=self.ledger.held_import_duty(id,&format!("account:treasury:{owner}")).unwrap_or_default();
                        let state=if arrived {"已入仓"} else if c.held {"受阻待续运"} else if c.returning {"退运中"} else {"在途"};
                        let good=self.macro_economy.commodity_info(&s.commodity).map_or(s.commodity.as_str(),|g|g.0);
                        text.push_str(&format!("。{center} · {good} {state} {:.3} 千克，净实付 {}，关税冻结 {}",
                            1000.*if arrived {s.received_units()} else {s.units},currency.amount(cost-frozen),currency.amount(frozen)));
                    }
                }
            }
        }
        let now = self.clock.snapshot().total_minutes;
        let mut sale_rules = None;
        for s in self.macro_economy.shipment_rows().filter(|s| s.relief_in_custody()) {
            let crate::formal_macro::SettlementMode::Relief(t) = s.settlement() else { continue };
            if t.owner != owner { continue; }
            let source = s.carriage.as_ref().and_then(|c| c.stock_markets.as_ref()).unwrap();
            let good = self.macro_economy.commodity_info(&s.commodity).map_or(s.commodity.as_str(), |g| g.0);
            let policy = sale_rules.get_or_insert_with(|| self.trade_policy());
            let why = self.relief_sale_block(s, policy, now).unwrap_or("待原仓付款回购");
            text.push_str(&format!("。{} 未送达，国库在 {} 保管 {} {:.3} 千克，{}",
                s.id, source[0], good, s.custody_units(now)*1000., why));
        }
        for r in self.ledger.personal_receipts(owner).filter(|r| r.incoming && r.kind=="goods"
            && r.id.starts_with("salvage:formal_shipment:")) {
            text.push_str(&format!("。{} 原仓回购，国库实收 {}",r.reference,currency.amount(r.amount)));
        }
        if !book.ration_signed(owner) && !book.stopped(owner,KEY) {
            let info=if !self.diplomatic_mandate(owner) {"暂无实控签发权"}
                else if !self.ration_demand(owner) {"当前无可采购缺口"}
                else if self.player_directs(owner) && !book.pending(owner,KEY) {"直接掌权，须先启动本批"}
                else if !book.pending(owner,KEY) && self.allocation_room(owner)==0 {"待执行名额"}
                else if self.discretionary_cash(owner)<=0 {"国库保留后无可用款"}
                else {"待四周核拨及可执行报价，签发后不可撤销"};
            text.push_str(&format!("。{info}"));
        }
        text
    }
}
