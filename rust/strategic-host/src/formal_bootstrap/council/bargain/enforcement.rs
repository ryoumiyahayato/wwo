//! A grievance preserves evidence, not an extra entitlement. The same reserve
//! can settle one qualifying watch once, before its original expiry.
use super::*;

pub(super) const ENFORCEMENT:&str="collective_agreement_enforcement";

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Complaint{
    pub(super) filed:i64,
    worked:i64,
    center:String,
    // The maximum residual on the complaint date, after all ordinary wages
    // due for the watch. Recovery cannot enlarge this amount.
    claims:BTreeMap<String,i64>,
}

impl InitialWorld {
    pub(super) fn missed_payroll(&self,id:&OrgId,n:u64)->Option<Complaint>{
        let o=self.org_registry.councils.offers.get(&n)?;
        let (at,_,people)=o.funded.as_ref()?;
        let m=self.motion(id,n).ok()?;
        let Measure::Bargain(b)=&m.measure else{return None};
        let filed=self.clock.snapshot().total_minutes;
        let worked=filed/MINUTES_PER_DAY*MINUTES_PER_DAY;
        if o.union!=*id || o.complaint.is_some() || b.scope.is_none() || m.stage!=Stage::Executing
            || self.clock.current_day()>=m.deadline || worked<=*at+MINUTES_PER_DAY || filed>*at+4*MINUTES_PER_DAY
            || self.bargaining_agent(id)!=Some(b.agent.as_str()) {return None;}
        let mut center=None;
        let mut claims=BTreeMap::new();
        for p in people{
            let Some(w)=self.work.factory_staff.get(p) else{continue};
            if w.end!=worked || w.start<(*at/MINUTES_PER_DAY+1)*MINUTES_PER_DAY || w.site!=b.site
                || w.operator!=b.operator || w.end-w.start!=b.hours*60 || !self.organization_has_member(id.as_str(),p)
                || self.shift_occupation(p).as_deref()!=b.scope.as_ref().map(|s|s.occupation.as_str()){continue;}
            let c=w.center.as_ref()?;
            let market=self.macro_economy.local.get(c)?;
            if market.factory_operator(&b.site,worked)!=Some(b.operator.as_str()){continue;}
            let pay=market.factory_worker_pay(p,&b.site,worked)?;
            if pay.ordinary_paid>=pay.ordinary_due || i64::from(pay.hours)!=b.hours{continue;}
            let ceiling=if let Some(s)=&b.sector{if !s.work_matches(self,b){continue;}s.floor}else if let Some(shop)=&b.shop{
                if !shop.applies(self,p){continue;}
                shop.floor(b.hours)?
            }else{self.worker_daily_basket(c)?};
            let due=pay.private_paid.checked_add(pay.ordinary_due)?;
            if ceiling<=due || due<=0{continue;}
            if center.as_ref().is_some_and(|prior|prior!=c){return None;}
            center=Some(c.clone());
            claims.insert(p.clone(),b.payable().min(ceiling-due));
        }
        Some(Complaint{filed,worked,center:center?,claims})
    }

    pub(in crate::formal_bootstrap) fn enforcement_site(&self,owner:&str)->bool{
        self.unpaid_union_watch(owner) || self.settled_bargain_drill(owner,false)
    }
    pub(super) fn unpaid_union_watch(&self,owner:&str)->bool{
        let Ok(id)=OrgId::new(owner) else{return false};
        self.organization_motions(&id).iter().any(|m|m.stage==Stage::Executing && self.missed_payroll(&id,m.number).is_some())
    }

    pub(super) fn complaint_action(&self,id:&OrgId,n:u64,manual:bool)->Option<String>{
        if !self.technology_known_by(id.as_str(),ENFORCEMENT,self.clock.current_day()){return None;}
        let agent=self.bargaining_agent(id)?;
        if manual && agent!=self.player || !manual && (agent==self.player || self.player_directs(id.as_str())){return None;}
        let c=self.missed_payroll(id,n)?;
        Some(format!("就 #{} 第 {} 日 {} 名会员欠薪班提出集体申诉 · 仅原冻结款，普通工资结清后复核，不延长原期限",n,c.worked/MINUTES_PER_DAY,c.claims.len()))
    }

    pub(super) fn file_complaint(&mut self,id:&OrgId,n:u64,manual:bool)->io::Result<()>{
        let text=self.complaint_action(id,n,manual).ok_or_else(||invalid("无有效欠薪班申诉权"))?;
        let claim=self.missed_payroll(id,n).ok_or_else(||invalid("原班欠薪已变动"))?;
        self.org_registry.councils.offers.get_mut(&n).unwrap().complaint=Some(claim);
        self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap().note=text;
        Ok(())
    }
}

impl Complaint {
    pub(super) fn valid(&self,w:&InitialWorld,o:&Offer,b:&Bargain,m:&Motion)->bool{
        let Some((at,_,people))=&o.funded else{return false};
        self.worked>*at+MINUTES_PER_DAY && self.filed<=*at+4*MINUTES_PER_DAY
            && self.filed<=w.clock.snapshot().total_minutes && self.filed/MINUTES_PER_DAY<m.deadline
            && self.filed/MINUTES_PER_DAY*MINUTES_PER_DAY==self.worked && !self.claims.is_empty()
            && w.held_before_retirement(o.union.as_str(),ENFORCEMENT,self.filed/MINUTES_PER_DAY)
            && self.claims.iter().all(|(p,&v)|people.contains(p) && v>0 && v<=b.payable()
                && self.check(w,p,b).is_some())
    }

    fn check(&self,w:&InitialWorld,p:&str,b:&Bargain)->Option<bool>{
        let market=w.macro_economy.local.get(&self.center)?;
        if market.factory_operator(&b.site,self.worked)!=Some(b.operator.as_str()){return None;}
        let pay=market.factory_worker_pay(p,&b.site,self.worked)?;
        if i64::from(pay.hours)!=b.hours || pay.ordinary_due<=0 {return None;}
        if pay.ordinary_paid<pay.ordinary_due{return Some(false);}
        (pay.last_paid_minute? > self.filed).then_some(true)
    }

    pub(super) fn recovered(&self,w:&InitialWorld,o:&Offer,b:&Bargain,batch:&str)->Vec<(String,String,i64)>{
        self.claims.iter().filter_map(|(p,&amount)|{
            if !self.check(w,p,b)? || !w.organization_has_member(o.union.as_str(),p){return None;}
            let wallet=w.ledger.default_account(p)?;
            (wallet.cash<=crate::formal_ledger::MAX_AMOUNT-amount)
                .then(||(format!("{batch}:{p}"),wallet.account_id.to_owned(),amount))
        }).collect()
    }
}
