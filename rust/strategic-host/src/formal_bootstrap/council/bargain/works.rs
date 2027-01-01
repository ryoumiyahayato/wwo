//! A shop representative may put two of their own settled watches before the
//! membership. The vote only sets a ceiling for a later bilateral contract.
use super::*;

pub(super) const WORKS:&str="works_councils";

#[derive(Clone,Debug,Eq,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ShopFloor {
    person:String,
    slot:usize,
    joined:i64,
    method:String,
    center:String,
    prior:i64,
    prior_hours:i64,
    prior_pay:i64,
    recent:i64,
    recent_pay:i64,
}

impl ShopFloor {
    pub(super) fn observed_day(&self)->u32{(self.recent/MINUTES_PER_DAY) as u32}
    pub(super) fn floor(&self,hours:i64)->Option<i64>{
        // Round the hourly floor down. Ignore a mere change of residual cents.
        if !(1..=24).contains(&self.prior_hours) || !(1..=24).contains(&hours)
            || self.recent_pay<=0 || self.prior_pay<=0 {return None;}
        let floor=(self.prior_pay/self.prior_hours).checked_mul(hours)?;
        (floor-self.recent_pay>=hours).then_some(floor)
    }

    pub(super) fn label(&self,hours:i64)->String {
        format!("车间同岗议薪 · 第 {} 日 {} 分/{}时 → 第 {} 日 {} 分/{}时",
            self.prior/MINUTES_PER_DAY,self.prior_pay,self.prior_hours,
            self.recent/MINUTES_PER_DAY,self.recent_pay,hours)
    }

    pub(super) fn valid(&self,b:&Bargain,m:&Motion)->bool{
        self.person.starts_with("person:") && self.person!=b.agent && self.person!=b.officer
            && b.scope.is_some() && self.slot==m.sponsor && self.slot<4
            && !self.center.is_empty() && !self.method.is_empty()
            && self.joined>=0 && self.joined<=m.opened
            && self.prior>0 && self.prior<self.recent && self.recent-self.prior<=7*MINUTES_PER_DAY
            && self.recent%MINUTES_PER_DAY==0 && self.prior%MINUTES_PER_DAY==0
            && (0..=3).contains(&(m.opened-self.recent/MINUTES_PER_DAY))
            && self.floor(b.hours).is_some_and(|v| b.limit<=v/b.hours && b.limit<=v-self.recent_pay)
    }

    pub(super) fn applies(&self,w:&InitialWorld,person:&str)->bool{
        let Some(b)=w.work.factory_staff.get(person) else{return false};
        b.center.as_ref()==Some(&self.center) && w.organization(&b.operator)
            .and_then(|r|r.firm.as_ref()).and_then(|f|w.enterprises.lines.get(f))
            .and_then(|line|line.method_on(b.end/MINUTES_PER_DAY)).is_some_and(|m|m.id==self.method)
    }

    pub(super) fn authorized(&self,w:&InitialWorld,id:&OrgId)->bool{
        let p=w.participation(id,&self.person);
        p.joined==Some(self.slot) && p.joined_day==Some(self.joined)
            && w.represents_faction(id,self.slot,&self.person)
            && w.organization_has_member(id.as_str(),&self.person)
            && w.technology_known_by(id.as_str(),WORKS,w.clock.current_day())
    }

    pub(super) fn has_voice(&self,slot:usize,person:&str)->bool{
        self.slot==slot && self.person==person
    }

    pub(super) fn included(&self,group:&BTreeMap<String,i64>)->bool{
        group.contains_key(&self.person)
    }
}

impl InitialWorld {
    pub(super) fn shop_case(&self,id:&OrgId,person:&str)->Option<Bargain>{
        let (shop,hours,before,after)=self.compare_shop_wages(id,person)?;
        if before/shop.prior_hours as f64<=after/hours as f64{return None;}
        self.employee_bargain(id,person,Some(shop))
    }

    fn compare_shop_wages(&self,id:&OrgId,person:&str)->Option<(ShopFloor,i64,f64,f64)>{
        let p=self.participation(id,person);
        let slot=p.joined?;
        if !self.represents_faction(id,slot,person) || !self.organization_has_member(id.as_str(),person){return None;}
        let (site,op,recent,hours,recent_pay,_)=self.paid_factory_terms(person)?;
        let current=self.work.factory_staff.get(person)?;
        let center=current.center.as_ref()?;
        let market=self.macro_economy.local.get(center)?;
        let line=self.enterprises.lines.get(self.organization(&op)?.firm.as_ref()?)?;
        let method=&line.method_on(recent/MINUTES_PER_DAY)?.id;
        let old=self.work.factory_history.get(person)?.iter()
            .filter(|r|r.site==site && r.operator==op && r.end<recent).max_by_key(|r|r.end)?;
        if old.center.as_ref()!=Some(center) || recent-old.end>7*MINUTES_PER_DAY
            || market.factory_operator(&site,old.end)!=Some(op.as_str())
            || line.method_on(old.end/MINUTES_PER_DAY)?.id!=*method {return None;}
        let pay=market.factory_worker_pay(person,&site,old.end)?;
        let prior_hours=i64::from(pay.hours);
        if prior_hours<=0 || prior_hours*60!=old.end-old.start || pay.ordinary_due!=pay.ordinary_paid{return None;}
        let (source,before)=market.unassisted_watch_weight(person,&site,old.end)?;
        let (payer,after)=market.unassisted_watch_weight(person,&site,recent)?;
        if source!=payer || before<=0.0 || after<=0.0{return None;}
        let shop=ShopFloor{person:person.into(),slot,joined:p.joined_day?,method:method.clone(),
            center:center.clone(),prior:old.end,prior_hours,prior_pay:pay.ordinary_paid.checked_add(pay.private_paid)?,
            recent,recent_pay};
        Some((shop,hours,before,after))
    }

    pub(in crate::formal_bootstrap) fn works_site(&self,owner:&str)->bool{
        let Ok(id)=OrgId::new(owner) else{return false};
        self.bargaining_agent(&id).is_some() && self.org_registry.councils.sessions.get(&id)
            .is_some_and(|c|c.participation.keys().any(|person|self.shop_case(&id,person).is_some()
                || self.compare_shop_wages(&id,person).is_some() && self.shift_occupation(person).is_some()
                    && self.audit_research_site(owner)))
    }

    pub(in crate::formal_bootstrap::council) fn works_agenda(&self,id:&OrgId)->Option<Measure>{
        self.technology_known_by(id.as_str(),WORKS,self.clock.current_day())
            .then(||self.shop_case(id,&self.player)).flatten().map(Measure::Bargain)
    }
}
