//! A waybill is evidence of a service purchased, not proof of an engine.
//! Capture the segment while the original rail plan still exists. Only the
//! final sale, with both freight and sale receipts, counts for study.
use super::*;
const SUBJECT:&str="steam_railway";
const COUNT:usize=5;

// A paid sale can still be ineligible as evidence of ordinary rail service.
fn ordinary_rail_service(good: &str, refund: i64, own_engine: bool) -> bool {
    crate::formal_macro::cold_chain::limits(good).is_none() && refund == 0 && !own_engine
}

#[test]
fn chilled_sale_refunds_and_own_engine_cannot_complete_rail_study() {
    assert!(crate::formal_macro::cold_chain::retention("fish", 48 * 60, 48 * 60) > 0.);
    assert_eq!(crate::formal_macro::cold_chain::retention("fish", 48 * 60, 0), 0.);
    assert!(!ordinary_rail_service("fish", 0, false));
    assert!(!ordinary_rail_service("bread", 0, false));
    assert!(!ordinary_rail_service("coal", 1, false));
    assert!(!ordinary_rail_service("coal", 0, true));
    assert!(ordinary_rail_service("coal", 0, false));
}

impl InitialWorld{
    fn rail_sample_gap(&self)->i64{
        i64::from(self.technologies()[SUBJECT].research_days.div_ceil((COUNT-1) as u16))
    }
    fn rail_sample(&self,lot:u64,edge:&str)->Option<&str>{
        let l=self.freight.lots.get(&lot)?;
        let [leg]=l.dispatches.as_slice() else{return None};
        if !ordinary_rail_service(&l.good, leg.refund_centimes,
            self.freight.trains.runs.contains_key(&leg.reservation_id)) { return None; }
        let terms=l.arbitrage.as_ref()?;
        terms.standing_route?;
        let owner=terms.standing_owner.as_ref()?.as_str();
        let n=self.transport.network();
        let s=n.segment(edge)?;
        let a=n.routing_node(&leg.from)?;
        let b=n.routing_node(&leg.to)?;
        let firm=self.organization(owner)?.firm.as_deref()?;
        let account=self.ledger.default_account(firm)?;
        (s.bidirectional && !s.prototype_only && s.mode==TransportMode::Rail
            && ((s.from==a && s.to==b)||(s.from==b && s.to==a))
            && firm==l.owner && n.routing_node(&l.origin)==Some(a) && leg.landed.as_ref()==Some(&leg.to)
            && leg.lost_milli<l.purchase_quantity()
            && leg.posted_fare(&self.ledger,account.account_id).ok()?>0 && l.spot_contract(&self.ledger)).then_some(owner)
    }
    fn rail_settled(&self,lot:u64,edge:&str,owner:&str,clear:bool)->Option<i64>{
        if self.rail_sample(lot,edge)!=Some(owner){return None}
        let l=self.freight.lots.get(&lot)?;
        let FreightState::Sold{destination,revenue_centimes,..}=&l.state else{return None};
        let leg=l.dispatches.first()?;
        if destination!=&leg.to || *revenue_centimes<=0{return None}
        let sale=format!("sale:{}",l.sale_reference(destination,self.transport.network()));
        let purchase=format!("purchase:{}",l.purchase_reference());
        let fare=format!("transport:fare:{}",leg.reservation_id);
        let m=self.ledger.payment_minute(&sale)?;
        if self.ledger.payment_minute(&purchase)?>m || self.ledger.payment_minute(&fare)?>m{return None}
        if clear && ([sale,purchase,fare,format!("transport:carrier:{}",leg.reservation_id)]
            .iter().any(|r|self.ledger.disputed(r)) || l.fills().iter().enumerate().any(|(i,p)|
                self.ledger.disputed(&format!("sale:{}",p.reference(lot,destination,i))))){return None}
        Some(m/DAY)
    }
    pub(in crate::formal_bootstrap::freight) fn receive_train_sample(&mut self,lot:u64,ticket:u64){
        let Some(l)=self.freight.lots.get(&lot) else{return};
        if !matches!(l.state,FreightState::Delivered{..}){return}
        let Some(edge)=self.transport.plan(ticket).and_then(direct) else{return};
        let Some(owner)=self.rail_sample(lot,edge) else{return};
        if self.research_committed_from(owner,SUBJECT).is_some()
            || self.technology_known_by(owner,SUBJECT,self.clock.current_day()){return}
        self.freight.trains.arrivals.insert(lot,edge.into());
    }
    pub(in crate::formal_bootstrap::freight) fn clear_train_sample(&mut self,lot:u64){
        self.freight.trains.arrivals.remove(&lot);
    }
    pub(in crate::formal_bootstrap::freight) fn settle_train_sample(&mut self,lot:u64){
        let Some(edge)=self.freight.trains.arrivals.remove(&lot) else{return};
        let Some(owner)=self.rail_sample(lot,&edge).map(str::to_owned) else{return};
        let Some(day)=self.rail_settled(lot,&edge,&owner,true) else{return};
        if self.technology_known_by(&owner,SUBJECT,day) || self.research_committed_from(&owner,SUBJECT).is_some()
            || self.clock.current_date().year<i64::from(self.technologies()[SUBJECT].available_from)
            || !self.retained_prerequisites(&owner,&self.technologies()[SUBJECT],day-1){return}
        if self.technology_v2.train_lessons.get(&owner).and_then(|b|b.get(&edge)).is_some_and(|v|
            v.len()>=COUNT || v.last().is_some_and(|&(_,d)|day-d<self.rail_sample_gap())
            || v.iter().any(|&(n,d)|self.rail_settled(n,&edge,&owner,true)!=Some(d))){return}
        self.technology_v2.train_lessons.entry(owner).or_default().entry(edge).or_default().push((lot,day));
    }
    pub(in crate::formal_bootstrap) fn train_mastered(&self,owner:&str,id:&str,day:i64)->bool{
        id==SUBJECT && self.technology_v2.train_lessons.get(owner).is_some_and(|b|
            b.values().any(|v|v.len()==COUNT && v[COUNT-1].1<=day))
    }
    pub(in crate::formal_bootstrap) fn train_evidence(&self,owner:&str)
        ->Option<(&'static str,usize,u32,(&'static str,&'static str))>{
        let v=self.technology_v2.train_lessons.get(owner)?.values().max_by_key(|v|(v.len(),v.last().map(|x|x.1)))?;
        Some((SUBJECT,v.len(),v.last()?.1 as u32,("同区间定期铁路货票实结","单")))
    }
    fn study_edge(&self,owner:&str,near:bool)->bool{
        let Some(lines)=self.technology_v2.train_lessons.get(owner) else{return false};
        let Some(o)=self.organization(owner).filter(|o|o.is_merchant()) else{return false};
        let Some(a)=o.firm.as_deref().and_then(|f|self.ledger.default_account(f)) else{return false};
        if !self.ledger.is_carrier_account(a.account_id) || !self.counter_open(owner){return false}
        lines.iter().any(|(edge,rows)|{
            let Some(&(last,d))=rows.last() else{return false};
            if near && (rows.len()+1!=COUNT || !(0..=self.rail_sample_gap()+TERM).contains(&(self.clock.current_day()-d))){return false}
            let Some(l)=self.freight.lots.get(&last) else{return false};
            let Some(leg)=l.dispatches.first() else{return false};
            l.origin==o.place && rows.iter().all(|&(lot,day)|self.rail_settled(lot,edge,owner,true)==Some(day))
                && self.train_line(edge,&l.origin,&leg.to).is_some_and(|(district,_)|litres(district).is_some_and(|n|n>0))
                && self.freight.standing.values().any(|r|r.owner.as_str()==owner && !r.manually_paused
                    && r.request.destination==leg.to && crate::formal_macro::cold_chain::limits(&r.request.good).is_none())
        })
    }
    pub(in crate::formal_bootstrap) fn merchant_rail_site(&self,owner:&str)->bool{self.study_edge(owner,false)}
    pub(in crate::formal_bootstrap) fn pending_train_study(&self,owner:&str,id:&str)->bool{id==SUBJECT && self.study_edge(owner,true)}
    pub(super) fn validate_train_lessons(&self)->io::Result<()>{
        let bad=||invalid("铁路学习与定期货票、实收或研究日期不符");
        let mut seen=BTreeSet::new();
        for (&lot,edge) in &self.freight.trains.arrivals{
            if self.rail_sample(lot,edge).is_none() || !matches!(self.freight.lots[&lot].state,FreightState::Delivered{..}){return Err(bad())}
        }
        for (owner,lines) in &self.technology_v2.train_lessons{
            if lines.is_empty() || lines.values().filter(|v|v.len()==COUNT).count()>1{return Err(bad())}
            let start=self.research_committed_from(owner,SUBJECT);
            for (edge,rows) in lines{
                if rows.is_empty() || rows.len()>COUNT || rows.len()==COUNT && start.is_some(){return Err(bad())}
                let mut previous=None;
                for &(lot,day) in rows{
                    if !(0..=self.clock.current_day()).contains(&day) || !seen.insert(lot)
                        || previous.is_some_and(|d:i64|day-d<self.rail_sample_gap())
                        || self.rail_settled(lot,edge,owner,false)!=Some(day)
                        || start.is_some_and(|d|d<day) || self.technology_known_by(owner,SUBJECT,day-1)
                        || !self.retained_prerequisites(owner,&self.technologies()[SUBJECT],day-1){return Err(bad())}
                    previous=Some(day);
                }
            }
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn train_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(SUBJECT){return}
        let b=&self.freight.trains;
        for (&id,p) in b.permits.iter().filter(|(_,p)|p.owner==owner){
            out.signed(SUBJECT,p.day,format!("路线 {id}"),format!("单班限 {} 分，待定期货票",p.limit));
        }
        let Some(e)=b.engines.get(owner) else{return};
        out.installed(SUBJECT,e.installed,e.home.clone(),format!("机车与给水棚实付 {} 分",e.cost()));
        let Some(t)=e.last else{return};
        let Some(r)=b.runs.get(&t).filter(|r|r.diesel.is_none()) else{return};
        let Some(l)=self.freight.lots.get(&r.lot) else{return};
        let Some(leg)=l.dispatches.first().filter(|s|s.landed.as_ref()==Some(&s.to) && s.refund_centimes==0) else{return};
        let receipt=format!("transport:carrier:{t}");
        let Some(at)=self.ledger.payment_minute(&receipt) else{return};
        if self.ledger.disputed(&receipt){return}
        out.used(SUBJECT,at/DAY,format!("{} → {} · 货票 {} · 往返耗煤 {} 公斤，用水 {} 升",e.home,r.to,r.lot,r.coal,r.coal*6),
            l.purchase_quantity()-leg.lost_milli,"毫单位实交");
    }
}
