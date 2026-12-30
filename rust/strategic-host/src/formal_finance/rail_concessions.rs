//! A concession is a signed claim on a physical rail segment's earned fares.
//! It never changes sovereignty and cannot fund works from future ticket sales.
use super::{invalid, CorridorWork, InitialWorld, Ledger, MAX_AMOUNT, PaymentLeg, TransportMode};
use crate::{formal_bootstrap::organization_diplomacy::Conflict, transport::operations::Plan};
use serde::{Deserialize,Serialize};
use std::{collections::BTreeMap,io};

#[derive(Clone, Default, Eq, PartialEq, Deserialize, Serialize)]
enum Operation { #[default] Lease, Sequestered, Redeemed }

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct RailConcession {
    pub(super) sovereign:String, investor:String, pub(super) investor_account:String,
    term_days:i64, started:i64, host_share_bp:u16, pub(super) redemption:i64,
    // Only actually paid supplies can be recovered from later earnings.
    pub(super) unrecovered:i64, operation:Operation,
}
impl RailConcession {
    pub(super) fn foreign_operation(&self)->bool {self.operation==Operation::Lease}
}
pub(super) struct RailOrder {
    pub(super) host:String, sovereign:String, investor:String,
    agents:Option<(String,String)>,
    host_share_bp:u16, term_days:i64, redemption:i64,
}
pub(super) fn review(edge:&str,day:i64)->bool {
    i64::from(edge.bytes().fold(0u32,|n,b|n.wrapping_mul(31).wrapping_add(u32::from(b)))%7)==day.rem_euclid(7)
}

impl InitialWorld {
    /// Both public principals must consent. A carrier acting as investor also
    /// signs through its own manager and pays out of its existing firm account.
    #[allow(clippy::too_many_arguments)]
    pub fn authorize_foreign_rail(&mut self,edge:&str,operator:&str,operator_agent:&str,slots:u32,
        host:&str,host_agent:&str,foreign:&str,foreign_agent:&str,carrier_funds:bool,
        host_share_bp:u16, term_days:i64, redemption_centimes:i64)->io::Result<()> {
        let order=RailOrder{host:host.into(),sovereign:foreign.into(),
            agents:Some((host_agent.into(),foreign_agent.into())),investor:if carrier_funds{operator}else{foreign}.into(),
            host_share_bp,term_days,redemption:redemption_centimes};
        self.authorize_works(edge,operator,operator_agent,slots,Some(host_agent),Some(order))
    }

    /// A private caller must present the named officer. The autonomous review
    /// also accepts a duly seated council, never an interim caretaker or a
    /// player-controlled government. Existing payments do not need to re-sign.
    pub(in crate::formal_bootstrap) fn public_works_authorized(&self, id:&str, agent:Option<&str>) -> bool {
        use crate::org_core::Principal;
        let Some(row) = self.org_registry.reporting_row(id) else { return false };
        if !self.diplomatic_mandate(id) || self.org_registry.office_is_acting(row.id()) { return false; }
        if let Some(person) = agent {
            return self.government_signatory(id, person) && self.org_can_borrow_or_transfer_asset(id, person);
        }
        if self.player_directs(id) { return false; }
        match self.org_registry.office_holder(row.id()) {
            Some(Principal::Person(p)) => self.org_can_borrow_or_transfer_asset(id,&p),
            Some(Principal::Faction(slot)) => row.factions().get(slot).is_some_and(|f| f.control.get() > 0),
            _ => false,
        }
    }

    pub(super) fn autonomous_foreign_rail(&self,id:&str,operator:&str)->io::Result<Option<RailOrder>> {
        let Some(edge)=self.transport.network().segment(id).filter(|e|e.mode==TransportMode::Rail) else{return Ok(None)};
        let Some(company)=self.organization(operator) else{return Ok(None)};
        let Some(home)=self.works_district(&company.place).and_then(|d|self.fiscal_district_owner(d)) else{return Ok(None)};
        let Some(host)=[&edge.from,&edge.to].into_iter().filter_map(|p|self.works_district(p).and_then(|d|self.fiscal_district_owner(d)))
            .find(|&g|g!=home) else{return Ok(None)};
        // Demand, operator authority and congestion were checked by the weekly
        // carrier review. A trade agreement is only eligibility, never a signature.
        if self.player_directs(host)||self.player_directs(home)||self.player_directs(operator) {
            return Err(invalid("铁路特许须待当事方签约。"));
        }
        Ok(Some(RailOrder{host:host.into(),sovereign:home.into(),agents:None,
            investor:operator.into(),host_share_bp:5000,term_days:3650,redemption:0}))
    }

    pub(super) fn sign_rail_grant(&self,r:RailOrder,operator:&str,host:&str,other:&str,canal:bool)->io::Result<RailConcession>{
        if canal||r.host!=host||r.sovereign==host||(other!=host && other!=r.sovereign)
            ||!(1..10000).contains(&r.host_share_bp)||!(28..=36500).contains(&r.term_days)
            ||!(0..=MAX_AMOUNT).contains(&r.redemption)
            ||!self.public_works_authorized(host,r.agents.as_ref().map(|(a,_)|a.as_str()))
            ||!self.public_works_authorized(&r.sovereign,r.agents.as_ref().map(|(_,a)|a.as_str()))
            ||!self.rail_concession_permitted(host,&r.sovereign) {return Err(invalid("两方尚未核准本段铁路特许条件。"))}
        let account=if r.investor==r.sovereign {
            self.ledger.default_account(&r.sovereign).filter(|a|a.account_id==format!("account:treasury:{}",r.sovereign))
        }else{
            let firm=self.organization(operator).filter(|o|o.id==r.investor && o.is_merchant()
                && self.works_district(&o.place).and_then(|d|self.fiscal_district_owner(d))==Some(&r.sovereign))
                .and_then(|o|o.firm.as_deref()).ok_or_else(||invalid("承投资方并非外方的运输商号。"))?;
            self.ledger.default_account(firm).filter(|a|self.ledger.is_carrier_account(a.account_id))
        }.ok_or_else(||invalid("投资方缺少可用本币账户。"))?;
        Ok(RailConcession{sovereign:r.sovereign,investor:r.investor,investor_account:account.account_id.into(),
            term_days:r.term_days,host_share_bp:r.host_share_bp,redemption:r.redemption,started:self.clock.current_day(),..Default::default()})
    }

    pub(super) fn concession_funding(&self,g:&RailConcession)->io::Result<i64>{
        let cash=self.ledger.opening_cash_available(&g.investor_account)?;
        Ok(if g.investor==g.sovereign {cash.min(self.discretionary_cash(&g.sovereign))}else{cash})
    }

    pub(super) fn review_rail_concession(&mut self,edge:&str,day:i64,minute:i64)->io::Result<()> {
        let row=&self.finance.works[edge];
        let Some(g)=row.concession.as_ref() else{return Ok(())};
        if !row.completed() || g.operation==Operation::Redeemed {return Ok(())}
        let Some(district)=row.district else{return Ok(())};
        // No right is inferred from foreign troop location. Only the existing
        // controller and the formal bilateral war state can sequester the grant.
        if self.fiscal_district_owner(district)!=Some(row.government.as_str()) {return Ok(())}
        let state=self.bilateral_relation(&row.government,&g.sovereign).map(|r|r.conflict);
        let host=row.government.clone(); let foreign=g.sovereign.clone();
        let (next,label,note)=match (state,&g.operation) {
            (Some(Conflict::War),Operation::Lease)=>(Operation::Sequestered,"接管","交战两方的铁路特许经营已由当地当局暂行接管。"),
            (Some(Conflict::War)|None,_)=>return Ok(()),
            (_,_) if day.saturating_sub(g.started)>=g.term_days
                && self.discretionary_cash(&host)>=g.redemption && self.ledger.room_for_receipt(&g.investor_account).unwrap_or(0)>=g.redemption=>{
                let from=self.ledger.treasury_account(&host)?;
                self.ledger.transfer(&format!("rail-redemption:{}",row.serial),&from,&g.investor_account,g.redemption,minute,"lease_rent",edge)?;
                (Operation::Redeemed,"赎回","期满赎价已经付清，本地当局收回铁路经营权。")
            }
            (_,Operation::Sequestered)=>(Operation::Lease,"复约","战事止息，铁路恢复原约经营。"),
            _=>return Ok(()),
        };
        self.finance.works.get_mut(edge).unwrap().concession.as_mut().unwrap().operation=next;
        self.report_rail_grant(&host,&foreign,edge,label,note,minute);
        Ok(())
    }

    pub(super) fn validate_rail_grant(&self,r:&CorridorWork,g:&RailConcession)->io::Result<()>{
        let expected=if g.investor==g.sovereign {
            Some(format!("account:treasury:{}",g.sovereign))
        }else if g.investor==r.operator {
            self.organization(&r.operator).and_then(|o|o.firm.as_deref()).and_then(|f|self.ledger.default_account(f))
                .filter(|a|self.ledger.is_carrier_account(a.account_id)).map(|a|a.account_id.into())
        }else{None};
        if r.canal||g.sovereign==r.government||!self.recognized_fiscal_owner(&g.sovereign)
            ||expected.as_deref()!=Some(g.investor_account.as_str())||self.ledger.room_for_receipt(&g.investor_account).is_none()
            ||!r.subscribed.is_empty()||!(1..10000).contains(&g.host_share_bp)||!(28..=36500).contains(&g.term_days)
            ||!(0..=r.last_day).contains(&g.started)||!(1..=MAX_AMOUNT).contains(&g.redemption)
            ||!(0..=MAX_AMOUNT).contains(&g.unrecovered)||(!r.completed() && g.operation!=Operation::Lease) {
            return Err(invalid("铁路特许账簿与工程不符。"))
        }
        Ok(())
    }
}

impl super::super::Finance {
    // Corridor work is keyed permanently by physical edge; authorize_works
    // refuses replacement. Do not silently assume an expired legacy batch paid zero.
    pub(in crate::formal_bootstrap) fn know_old_population_rail(&self, at:i64,
        segments:Option<&[String]>, paid:&BTreeMap<usize,[i64;2]>) -> bool {
        let day=at/crate::formal_clock::MINUTES_PER_DAY;
        let possible=|w:&CorridorWork| w.concession.as_ref().is_some_and(|g|g.started<=day);
        match segments {
            Some(legs)=>legs.iter().enumerate().all(|(i,s)| paid.contains_key(&i)
                || !self.works.get(s).is_some_and(possible)),
            None=>!self.works.values().any(possible),
        }
    }

    pub(in crate::formal_bootstrap) fn confirm_rail_recipient(&self,segment:&str,side:usize,to:&str)->bool {
        self.works.get(segment).and_then(|w|Some((w,w.concession.as_ref()?))).is_some_and(|(w,g)|
            w.completed() && if side==0 {to.strip_prefix("account:treasury:")==Some(w.government.as_str())}
                else {side==1 && to==g.investor_account})
    }

    /// Freeze original eligible ordinals, not tariff estimates or future works.
    pub(in crate::formal_bootstrap) fn original_migration_rail_legs(&self,plan:&Plan)
        -> std::collections::BTreeSet<usize> {
        plan.route().legs.iter().enumerate().filter_map(|(i,leg)|
            (plan.leg_fare(i)>0 && self.works.get(&leg.segment_id)
                .is_some_and(|r|r.completed() && r.concession.is_some())).then_some(i)).collect()
    }

    /// Called only on a successfully paid fare. Reimburse actual maintenance,
    /// divide the remainder and leave each recipient's centime rounding on its own side.
    pub(in crate::formal_bootstrap) fn divide_rail_fares(&mut self,plan:&Plan,ledger:&mut Ledger,id:u64,carrier:&str,minute:i64)->io::Result<()>{
        self.divide_rail_fares_selected(plan,ledger,id,carrier,minute,None)
    }

    pub(in crate::formal_bootstrap) fn divide_rail_fares_selected(&mut self,plan:&Plan,
        ledger:&mut Ledger,id:u64,carrier:&str,minute:i64,
        original:Option<&std::collections::BTreeSet<usize>>)->io::Result<()> {
        if self.works.is_empty(){return Ok(())}
        for (i,leg) in plan.route().legs.iter().enumerate() {
            if original.is_some_and(|signed|!signed.contains(&i)){continue;}
            let Some(row)=self.works.get_mut(&leg.segment_id).filter(|r|r.completed()) else{continue};
            let Some(g)=row.concession.as_mut() else{continue};
            let batch=format!("rail-rent:{id}:{i}");
            if ledger.has_payment_batch(&batch){continue}
            let gross=plan.leg_fare(i); if gross<=0 {continue}
            let recovery=if g.foreign_operation(){gross.min(g.unrecovered)}else{0};
            let host_due=if g.foreign_operation(){
                (i128::from(gross-recovery)*i128::from(g.host_share_bp)/10000) as i64
            }else{gross};
            let host=format!("account:treasury:{}",row.government);
            let ids=[format!("{batch}:host"),format!("{batch}:investor")];
            let legs=[(host.as_str(),host_due),(g.investor_account.as_str(),gross-host_due)]
                .into_iter().enumerate().filter(|(_, (dest,n))| *dest!=carrier && *n>0)
                .map(|(j,(to,amount))|PaymentLeg{id:&ids[j],from:carrier,to,amount,kind:"lease_rent",reference:&leg.segment_id})
                .collect::<Vec<_>>();
            ledger.batch_payment(&batch,&legs,minute,&BTreeMap::new())?;
            g.unrecovered-=recovery;
        }
        Ok(())
    }
}
