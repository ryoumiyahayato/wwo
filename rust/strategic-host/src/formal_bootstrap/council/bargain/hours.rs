//! A collective ceiling for ordinary underground relief, not a rewrite
//! of individual closing watches, skilled posts or national factory acts.
use super::*;

pub(super) const HOURS:&str="eight_hour_day";
#[derive(Clone,Debug,Eq,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Relief {
    method:String,
    pub(super) signed:Option<i64>,
    // Closed shifts only. Counts people who split existing paid piecework.
    pub(super) served:Option<(i64,i64)>,
}

impl InitialWorld {
    fn mine_case(&self,id:&OrgId,person:&str)->Option<Bargain>{
        if !self.organization_has_member(id.as_str(),person){return None;}
        let agent=self.bargaining_agent(id)?;
        let (site,operator,end,hours,_,_)=self.paid_factory_terms(person)?;
        let day=end/MINUTES_PER_DAY;
        if day!=self.clock.current_day() || agent==person || hours!=8 {return None;}
        let org=self.organization(&operator)?;
        let key=OrgId::new(&operator).ok()?;
        let officer=self.org_registry.office_person(&key).or_else(||org.principal()).unwrap_or(&operator);
        if officer==agent || officer==person || officer!=operator && !self.personal_signature_available(officer) || !self.enterprise_consent(&operator,officer){return None;}
        let row=self.meeting_body(&key).ok()?;
        if row.status()!=Status::Active || self.shift_occupation(person).as_deref()!=Some("laborer"){return None;}
        let firm=org.firm.as_ref()?;
        let line=self.enterprises.lines.get(firm)?;
        let p=&line.plant;
        let (good,_)=p.resource_lot()?;
        let method=line.method_on(day)?;
        if !matches!(good,"coal"|"iron_ore"|"copper_ore") || p.site()!=site || p.ordinary_posts()==0
            || p.organization()!=operator || line.state.operating_id()!=Some(method.id.as_str())
            || self.minerals().get(p.district_id.index() as u16,good)?.reserve_milli()==0 {return None;}
        let batches=*self.enterprises.industry_daily_batches.get(firm)?;
        let center=self.work.factory_staff.get(person)?.center.as_ref()?;
        if self.market_center_at(&self.organization(id.as_str())?.place)?.as_str()!=center.as_str(){return None;}
        let actual=self.macro_economy.local.get(center)?.ordinary_shift_hours(&site,end)?;
        if batches<=0 || actual<=8.*(batches*p.ordinary_posts()) as f64+1e-8{return None;}
        Some(Bargain{officer:officer.into(),agent:agent.into(),site,operator,hours,limit:0,seats:1,
            scope:Some(Trade{charter:row.charter(),occupation:"laborer".into()}),
            relief:Some(Relief{method:method.id.clone(),signed:None,served:None}),shop:None,mediation:None,sector:None})
    }
    pub(in crate::formal_bootstrap) fn mine_hours_site(&self,owner:&str)->bool {
        let Ok(id)=OrgId::new(owner) else{return false};
        self.bargaining_agent(&id).is_some() && self.work.factory_staff.keys().any(|p|self.mine_case(&id,p).is_some())
    }
    pub(in crate::formal_bootstrap::council) fn hours_agenda(&self,id:&OrgId)->Option<Measure>{
        if !self.technology_known_by(id.as_str(),HOURS,self.clock.current_day()){return None;}
        self.work.factory_staff.keys().find_map(|p|self.mine_case(id,p)).map(Measure::Bargain)
    }
    pub(super) fn check_hours_offer(&self,id:&OrgId,b:&Bargain)->io::Result<()> {
        if self.technology_known_by(id.as_str(),HOURS,self.clock.current_day())
            && self.work.factory_staff.keys().any(|p|self.mine_case(id,p).as_ref()==Some(b))
            && !self.org_registry.councils.offers.iter().any(|(&n,o)|self.motion(&o.union,n).is_ok_and(|m|
                matches!(&m.measure,Measure::Bargain(other) if other.site==b.site && other.relief.as_ref().is_some_and(|r|r.signed.is_some())))){
            Ok(())
        }else{Err(invalid("无本矿实付超时作业，或授权、工种、轮班协议已变"))}
    }
    pub(super) fn sign_mine_hours(&mut self,id:&OrgId,n:u64,b:&Bargain)->io::Result<()> {
        let now=self.clock.snapshot().total_minutes;
        if self.org_registry.councils.offers.get(&n).is_none_or(|o|o.union!=*id || o.funded.is_some())
            || self.motion(id,n)?.deadline<=now/MINUTES_PER_DAY+2
            || b.officer!=b.operator && !self.personal_signature_available(&b.officer) {
            return Err(invalid("矿厂代表、原件或后续轮班期限不足"));
        }
        let m=self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap();
        let Measure::Bargain(terms)=&mut m.measure else{return Err(invalid("缺轮班提案"))};
        terms.relief.as_mut().unwrap().signed=Some(now);
        m.note="双方已签。保留已排末班，隔日起至期限内首个超时生产日按实增配普工，缺员限产。".into();
        Ok(())
    }

    // Extract the few binding orders before the two industrial bidding passes.
    pub(in crate::formal_bootstrap) fn mine_hour_orders(&self,day:i64)->BTreeMap<String,(String,u64)> {
        self.org_registry.councils.offers.iter().filter_map(|(&n,o)|{
            let m=self.motion(&o.union,n).ok()?;
            let Measure::Bargain(b)=&m.measure else{return None};
            let r=b.relief.as_ref()?;
            if r.signed?/MINUTES_PER_DAY+2>day || day>=m.deadline || r.served.is_some(){return None;}
            let line=self.enterprises.lines.get(self.organization(&b.operator)?.firm.as_ref()?)?;
            (line.plant.site()==b.site && line.state.operating_id()==Some(r.method.as_str()))
                .then(||(b.operator.clone(),(b.site.clone(),n)))
        }).collect()
    }
    pub(in crate::formal_bootstrap) fn mark_mine_hours(&mut self,day:i64,worked:Vec<(u64,i64)>){
        for (n,extra) in worked {
            let Some(id)=self.org_registry.councils.offers.get(&n).map(|o|o.union.clone()) else{continue};
            if let Some(m)=self.chamber_mut(&id).motions.iter_mut().find(|m|m.number==n){
                if let Measure::Bargain(terms)=&mut m.measure {
                    if let Some(r)=&mut terms.relief {r.served=Some((day,extra));}
                }
            }
        }
    }
    pub(super) fn valid_mine_hours(&self,id:&OrgId,m:&Motion,b:&Bargain,r:&Relief)->bool {
        let offer=self.org_registry.councils.offers.get(&m.number);
        b.shop.is_none() && b.sector.is_none() && b.mediation.is_none() && b.limit==0 && b.seats==1 && b.hours==8
            && b.scope.as_ref().is_some_and(|s|s.occupation=="laborer") && !r.method.is_empty()
            && self.held_before_retirement(id.as_str(),HOURS,m.opened)
            && offer.is_none_or(|o|o.funded.is_none() && o.complaint.is_none())
            && r.signed.is_none_or(|at|at/MINUTES_PER_DAY>=m.implementation_day() && at<=self.clock.snapshot().total_minutes
                && at/MINUTES_PER_DAY+2<m.deadline && (m.closed.is_some() || offer.is_some_and(|o|o.proposed<=at)))
            && (m.stage==Stage::Completed)==r.served.is_some()
            && r.served.is_none_or(|(d,k)|k>0 && m.closed==Some(d) && d<m.deadline && r.signed.is_some_and(|at|at/MINUTES_PER_DAY+2<=d))
            && !self.ledger.has_payment_batch(&payroll(m.number))
    }
}
