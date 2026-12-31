//! The listed price is for drawings. It buys no shift or instructor.
//! A daytime instruction expires at the next close, after today's acceptances.
use super::*;
use std::collections::BTreeSet;
use crate::formal_bootstrap::market_party::OrgId;

#[derive(Default,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap::technology_v2) struct LicenseDesk {
    #[serde(default,skip_serializing_if="BTreeSet::is_empty")]
    withdrawn:BTreeSet<String>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    automatic:BTreeMap<String,String>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    signed:BTreeMap<String,String>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    requests:BTreeMap<String,Request>,
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    person:String, seller:String, trade:Trade, fee:i64, minute:i64,
    priority:Option<i64>,
}

impl LicenseDesk {
    pub(in crate::formal_bootstrap::technology_v2) fn empty(&self)->bool {
        self.withdrawn.is_empty() && self.automatic.is_empty() && self.signed.is_empty() && self.requests.is_empty()
    }
}

impl InitialWorld {
    fn patent_signatory<'a>(&'a self,org:&'a str)->Option<&'a str> {
        let o=self.organization(org)?;
        let key=OrgId::new(org).ok()?;
        let signer=self.org_registry.office_person(&key).or_else(||o.principal()).unwrap_or(org);
        (self.enterprise_consent(org,signer) && (signer==org || self.personal_signature_available(signer))).then_some(signer)
    }

    fn patent_site(&self,id:&str,t:Trade)->bool {
        let Some(p)=self.operating_workshop(id) else {return false};
        Trade::line(p)==Some(t) && self.organization_operating(id)
            && self.finance.private_credit.active_operator(id)==Some(id)
            && !self.enterprises.stopped.contains(&p.firm())
            && !self.org_registry.allocation.stopped(id,"production")
            && !self.enterprises.industry_restart_limits.contains_key(&p.firm())
            && !self.enterprises.construction.removed(&p.firm())
            && !self.license_research_stopped(id) && self.wages.unpaid_for(&p.account())==0
            && self.exchange_government(id).is_some()
    }

    pub(super) fn may_supply_drawings(&self,seller:&str,t:Trade)->bool {
        self.patent_site(seller,t) && self.technology_known_by(seller,t.tech(),self.clock.current_day())
    }

    pub(super) fn live_offer(&self,seller:&str,t:Trade)->bool {
        let book=&self.technology_v2;
        if !book.license_offers.contains(seller) || !self.may_supply_drawings(seller,t) {return false;}
        if let Some(person)=book.licenses.automatic.get(seller) {
            return !self.player_directs(seller) && person!=&self.player
                && self.patent_signatory(seller)==Some(person.as_str());
        }
        if let Some(person)=book.licenses.signed.get(seller) {
            return self.enterprise_consent(seller,person);
        }
        // Legacy manual offers have no signer. Demand live operating authority.
        self.patent_signatory(seller).is_some()
    }

    pub(in crate::formal_bootstrap) fn automatic_patent(&self,id:&str)->bool {
        self.technology_v2.licenses.automatic.contains_key(id)
    }

    pub(in crate::formal_bootstrap) fn live_patent_listing(&self,id:&str)->bool {
        self.operating_workshop(id).and_then(Trade::line).is_some_and(|t|self.live_offer(id,t))
    }

    pub(in crate::formal_bootstrap) fn suspend_drawing_orders(&mut self,id:&str) {
        self.cancel_patent_request(id);
        self.technology_v2.licenses.requests.retain(|_,r|r.seller!=id);
    }

    fn revoke_drawings(&mut self,id:&str) {
        let b=&mut self.technology_v2;
        b.licenses.automatic.remove(id);
        b.licenses.signed.remove(id);
        b.licenses.requests.retain(|_,r|r.seller!=id);
        b.license_offers.remove(id);
    }

    pub(in crate::formal_bootstrap) fn review_patent_listing(&mut self,id:&str) {
        let Some(p)=self.operating_workshop(id) else {return};
        let Some(t)=Trade::line(p) else {return};
        let automatic=self.automatic_patent(id);
        if self.technology_v2.licenses.withdrawn.contains(id)
            || !automatic && self.technology_v2.license_offers.contains(id) {return;}
        let signer=self.patent_signatory(id).filter(|&who|who!=self.player && !self.player_directs(id));
        // Registered foreign works of the same trade are public. Never query
        // a potential buyer's knowledge, account, staffing or order book.
        let list=signer.is_some() && self.may_supply_drawings(id,t) && self.paid_commercial_shift(p)
            && self.enterprise_opening.industry.values().any(|other|
                other.polity!=p.polity && Trade::line(other)==Some(t)
                && !self.enterprises.construction.removed(&other.firm()));
        let actor=signer.map(str::to_owned);
        if automatic && (!list || self.technology_v2.licenses.automatic.get(id)!=actor.as_ref()) {
            self.revoke_drawings(id);
            return;
        }
        if let Some(actor)=actor.filter(|_|list && !automatic) {
            self.technology_v2.license_offers.insert(id.into());
            self.technology_v2.licenses.automatic.insert(id.into(),actor);
        }
    }

    pub fn list_workshop_patent(&mut self,grantor:&str,listed:bool)->io::Result<bool> {
        if !self.player_controls_research(grantor) || self.finance.private_credit.active_operator(grantor)!=Some(grantor) {
            return Err(invalid("无权代表该厂签发工艺许可。"));
        }
        let Some(t)=self.operating_workshop(grantor).and_then(Trade::line) else {return Ok(false)};
        if !listed {
            if !self.technology_v2.license_offers.contains(grantor) {return Ok(false);}
            self.revoke_drawings(grantor);
            self.technology_v2.licenses.withdrawn.insert(grantor.into());
            return Ok(true);
        }
        if !self.may_supply_drawings(grantor,t) || !self.technology_v2.license_offers.insert(grantor.into()) {
            return Ok(false);
        }
        self.technology_v2.licenses.withdrawn.remove(grantor);
        self.technology_v2.licenses.signed.insert(grantor.into(),self.player.clone());
        Ok(true)
    }

    fn open_license_slot(&self,buyer:&str,t:Trade)->bool {
        self.patent_site(buyer,t)
            && self.technology_v2.workshops.get(buyer).is_none_or(|w|
                w.trade==t && w.license.is_none() && w.verified.is_none() && w.shift_seals.is_empty())
            && self.research_progress(buyer).is_none_or(|r|r.technology==t.tech()
                && self.paid_workshop_priority(buyer,t.tech(),None).is_some())
            && !self.technology_known_by(buyer,t.tech(),self.clock.current_day())
    }

    fn prospective_license(&self,buyer:&str,seller:&str,t:Trade)->bool {
        let Some((b,s))=self.operating_workshop(buyer).zip(self.operating_workshop(seller)) else {return false};
        b.polity!=s.polity && self.live_offer(seller,t) && self.open_license_slot(buyer,t)
            && !self.exchange_supplier(buyer,&b.polity,t,self.clock.current_day())
            && self.exchange_government(seller)!=self.exchange_government(buyer)
            && self.ledger.default_account(&b.firm()).zip(self.ledger.default_account(&s.firm()))
                .is_some_and(|(a,z)|a.account_id==b.account() && z.account_id==s.account()
                    && a.account_id!=z.account_id && a.denomination==z.denomination)
    }

    // Estimate access using the just-paid queue and signed priorities only.
    // This does not book the mentor: each later shift competes normally.
    pub(super) fn useful_license(&self,buyer:&str,seller:&str,t:Trade,fee:i64,minute:i64)->bool {
        if minute!=self.clock.snapshot().total_minutes || minute%MINUTES_PER_DAY!=0
            || fee!=i64::from(self.technologies()[t.tech()].research_days)
            || !self.prospective_license(buyer,seller,t) {return false;}
        let Some(day)=self.technology_v2.last_workshop_shift_day.filter(|&d|i64::from(d)==minute/MINUTES_PER_DAY)
            else {return false};
        let Some(p)=self.operating_workshop(buyer) else {return false};
        if !self.paid_commercial_shift_on(p,i64::from(day)) {return false;}
        let cap=self.workshop_capacity(&p.labor_pool,day.saturating_add(1));
        if cap==0 {return false;}
        let firm=p.firm();
        self.workshop_queue(day,Some(&p.labor_pool)).iter().position(|r|r.1==firm)
            .is_some_and(|i|(i as u64)<cap) && self.workshop_license_budget(buyer).is_some_and(|n|n>=fee)
    }

    pub(in crate::formal_bootstrap) fn public_drawings(&self,buyer:&str)->Vec<(&str,&'static str)> {
        let Some(t)=self.operating_workshop(buyer).and_then(Trade::line) else {return Vec::new()};
        if !self.player_controls_research(buyer) || self.technology_v2.licenses.requests.contains_key(buyer) {return Vec::new();}
        self.technology_v2.license_offers.iter().filter(|s|self.prospective_license(buyer,s,t))
            .map(|s|(s.as_str(),t.tech())).collect()
    }

    pub(in crate::formal_bootstrap) fn patent_request(&self,buyer:&str)->Option<(&str,&'static str,i64)> {
        let r=self.technology_v2.licenses.requests.get(buyer)?;
        Some((&r.seller,r.trade.tech(),r.minute))
    }

    pub(in crate::formal_bootstrap) fn cancel_patent_request(&mut self,buyer:&str) {
        self.technology_v2.licenses.requests.remove(buyer);
    }

    fn visitor_present(&self,buyer:&str,seller:&str)->bool {
        self.player_controls_research(buyer) && self.organization(seller)
            .is_some_and(|s|self.player_current_place()==Some(s.place.as_str()))
    }

    // Preserve the direct purchase contract. No request or future debit is
    // created by a caller expecting a final yes/no answer.
    pub fn purchase_workshop_license(&mut self,buyer:&str,seller:&str,tech:&str)->io::Result<bool> {
        Ok(self.sign_drawings(buyer,seller,tech,false)?==crate::formal_bootstrap::tech::DrawingDecision::Paid)
    }

    pub(in crate::formal_bootstrap) fn sign_drawings(&mut self,buyer:&str,seller:&str,tech:&str,defer:bool)
        ->io::Result<crate::formal_bootstrap::tech::DrawingDecision> {
        use crate::formal_bootstrap::tech::DrawingDecision::*;
        self.ensure_no_incomplete_day()?;
        self.check_leisure()?;
        let Some(t)=self.operating_workshop(buyer).and_then(Trade::line) else {return Ok(Rejected)};
        if t.tech()!=tech || !self.visitor_present(buyer,seller) || !self.prospective_license(buyer,seller,t)
            || self.technology_v2.licenses.requests.contains_key(buyer) {return Ok(Rejected);}
        let fee=i64::from(self.technologies()[tech].research_days);
        let minute=self.clock.snapshot().total_minutes;
        if self.workshop_license_budget(buyer).is_none_or(|cap|cap<fee) {return Ok(Rejected);}
        if minute%MINUTES_PER_DAY==0 && self.settle_workshop_license(seller,buyer,t,fee,minute)? {return Ok(Paid);}
        if !defer {return Ok(Rejected);}
        let r=Request{person:self.player.clone(),seller:seller.into(),trade:t,fee,minute,
            priority:self.paid_workshop_priority(buyer,tech,None)};
        self.technology_v2.licenses.requests.insert(buyer.into(),r);
        Ok(Pending)
    }

    pub(in crate::formal_bootstrap) fn close_patent_requests(&mut self)->io::Result<()> {
        let now=self.clock.snapshot().total_minutes;
        let requests=std::mem::take(&mut self.technology_v2.licenses.requests);
        for (buyer,r) in requests {
            if r.minute/MINUTES_PER_DAY+1!=now/MINUTES_PER_DAY || r.person!=self.player
                || !self.visitor_present(&buyer,&r.seller)
                || self.paid_workshop_priority(&buyer,r.trade.tech(),None)!=r.priority {continue;}
            self.settle_workshop_license(&r.seller,&buyer,r.trade,r.fee,now)?;
        }
        Ok(())
    }

    pub(super) fn validate_license_desk(&self)->io::Result<()> {
        let b=&self.technology_v2;
        let d=&b.licenses;
        if d.withdrawn.iter().any(|s|b.license_offers.contains(s)
            || self.operating_workshop(s).and_then(Trade::line).is_none())
            || d.automatic.keys().any(|s|d.signed.contains_key(s))
            || d.automatic.iter().chain(&d.signed).any(|(s,p)|!b.license_offers.contains(s) || p.is_empty() || p.len()>512)
            {return Err(invalid("工艺许可挂牌授权无效"));}
        for (buyer,r) in &d.requests {
            if r.minute<0 || r.minute>self.clock.snapshot().total_minutes || r.minute/MINUTES_PER_DAY!=self.clock.current_day()
                || r.person.is_empty() || r.person.len()>512 || !b.license_offers.contains(&r.seller)
                || buyer==&r.seller || [buyer,&r.seller].iter().any(|o|self.operating_workshop(o).and_then(Trade::line)!=Some(r.trade))
                || r.fee!=i64::from(self.technologies()[r.trade.tech()].research_days)
                || r.priority.is_some_and(|p|p<0 || p>r.minute) {return Err(invalid("工艺许可委托无效"));}
        }
        Ok(())
    }
}
