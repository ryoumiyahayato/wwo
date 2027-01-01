//! One bed, one eight-hour stay per service day. A consent can authorize
//! one referral only. It does not release money or reserve an occupied bed.
use super::*;
use crate::formal_bootstrap::market_party::OrgId;
const NETWORK:&str="public_health_network";
const SHIFT:i64=8;

#[derive(Clone,Serialize,Deserialize,PartialEq)]
#[serde(deny_unknown_fields)]
struct Sponsor { id:String, actor:String }
#[derive(Clone,Serialize,Deserialize,PartialEq)]
#[serde(deny_unknown_fields)]
struct Terms {
    manager:String, sponsor:Option<Sponsor>, wages:i64, materials:[i64;2], market:String,
}
impl Terms {
    fn supplies(&self)->i64 {self.materials[0].saturating_add(self.materials[1])}
    fn public(&self)->i64 {self.wages.saturating_add(if self.sponsor.is_some(){0}else{self.supplies()})}
    fn code(&self)->String {
        let (id,actor)=self.sponsor.as_ref().map_or(("",""),|s|(s.id.as_str(),s.actor.as_str()));
        format!("{}:{id}:{actor}:{}:{}:{}:{}",self.manager,self.wages,self.materials[0],self.materials[1],self.market)
    }
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Referral {
    signed:i64, terms:Terms, government:bool, association:bool,
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap::ai) struct Stay {
    patient:String, center:String, day:i64, referral:Referral,
}
impl Stay {
    pub(in crate::formal_bootstrap::ai) fn public(&self)->i64 {self.referral.terms.public()}
    fn batch(&self,v:&Visit)->String {
        format!("short-stay:{}:{}:{}:{}",v.batch(&self.patient),self.referral.signed,self.day,self.referral.terms.code())
    }
    fn ids(&self,v:&Visit)->[String;3]{["shift","soap","cotton_cloth"].map(|key|format!("{}:{key}",self.batch(v)))}
}
#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(in crate::formal_bootstrap::ai::clinic) struct Admissions {
    waiting:BTreeMap<String,Referral>,
    used:BTreeMap<String,Stay>,
    #[serde(skip)] present:BTreeSet<String>,
}
impl Admissions {
    pub(in crate::formal_bootstrap::ai::clinic) fn ward_claim(&self,_:&Care,center:&str,day:i64)->bool{
        self.used.values().any(|r|r.day==day && r.center==center)
    }
    pub(in crate::formal_bootstrap::ai::clinic) fn keep(&self,id:&str)->bool {self.waiting.contains_key(id)||self.used.contains_key(id)}
    pub(in crate::formal_bootstrap::ai::clinic) fn retain(&self,c:&Care,live:&mut crate::formal_ledger::Retention){
        for (id,s) in &self.used {if let Some(v)=c.served.get(id){live.ids.extend(s.ids(v));}}
    }
    pub(in crate::formal_bootstrap::ai::clinic) fn spent(&self,c:&Care,owner:&str,since:i64)->i64{
        self.used.values().filter(|s|s.day*MINUTES_PER_DAY>since)
            .filter(|s|c.served.get(&s.patient).is_some_and(|v|v.request.owner==owner)).fold(0i64,|n,s|n.saturating_add(s.public()))
    }
}
impl InitialWorld {
    fn ward_sponsor(&self,w:&Ward,p:&str,cost:i64)->Option<Sponsor>{
        let q=&w.order;
        self.ledger.organization_fund_ids().find_map(|id|{
            let org=self.organization(id)?;
            if org.kind!=OrganizationKind::MutualAid || org.place!=q.place
                || self.effective_organization_role(id,p)!=Some(OrganizationRole::Member) {return None;}
            let actor=self.active_coordinator(id)?;
            if actor==p || self.org_registry.allocation.stopped(id,"activity") || Some(actor)==self.ward_manager(&q.owner) || self.civic_research_surplus(id)?.2<cost{return None;}
            Some(Sponsor{id:id.into(),actor:actor.into()})
        })
    }
    fn stay_terms(&self,p:&str,network:bool)->Option<Terms>{
        self.ward_estimate(p,network,false)
    }
    fn ward_estimate(&self,p:&str,network:bool,study:bool)->Option<Terms>{
        let c=&self.character_actions.care;
        let v=c.served.get(p)?;
        let r=&v.request;
        let w=c.hospitals.rooms.get(&r.center)?;
        let q=&w.order;
        let day=self.clock.current_day();
        let manager=self.ward_manager(&r.owner)?;
        if q.owner!=r.owner || q.pool!=r.pool || self.current_place(p)!=Some(q.place.as_str())
            || !self.care_present(p,r) || !study && !self.needs_care(p) || !self.care_staff(r)
            || w.accepted.as_ref()?.0>day || !self.ward_clear(w) || manager==p
            || !(1..=2*TERM).contains(&(day-v.day)) || !study && c.hospitals.admissions.used.contains_key(p)
            || self.ledger.disputed(&v.batch(p)) || v.tickets(p).iter().any(|k|self.ledger.disputed(k))
            || (manager==self.player && self.approved_member_target(&q.owner,"housing").is_none()){return None;}
        let quote=self.care_quote(r)?;
        let wages=quote.fees[0].checked_mul(SHIFT)?;
        let node=&self.macro_economy.local[&r.center];
        let price=|g|self.macro_economy.construction_input_quote(&node.unit,&r.center,g,SHIFT).ok();
        let materials=[price("soap")?,price("cotton_cloth")?];
        let cost=materials[0].checked_add(materials[1])?;
        if wages.checked_add(cost)?>MAX_AMOUNT || materials.iter().any(|&n|n<=0) || node.receipts_due>MAX_AMOUNT-cost
            || self.ledger.default_account(&quote.market).is_some_and(|a|a.cash>MAX_AMOUNT-cost)
            || node.class_accounts?[2].closing_income.unwrap_or(0)>MAX_AMOUNT-wages
            || self.ledger.household_wallets(&q.center,day*MINUTES_PER_DAY).ok()?[2].cash>MAX_AMOUNT-wages{return None;}
        let sponsor=if network {Some(self.ward_sponsor(w,p,cost)?)} else {None};
        Some(Terms{manager:manager.into(),sponsor,wages,materials,market:quote.market})
    }
    pub(in crate::formal_bootstrap) fn network_site(&self,owner:&str)->bool {
        let c=&self.character_actions.care;
        c.served.iter().any(|(p,v)|v.request.owner==owner && self.paid_study_sample(owner,v.day*MINUTES_PER_DAY,v.tickets(p))
            && self.ward_estimate(p,true,true)
            .is_some_and(|t|{let (budget,shared)=self.civic_authority(owner);t.public()<=budget.min(shared)}))
    }
    fn stay_offer(&self,p:&str)->Option<Referral>{
        let c=&self.character_actions.care;
        let v=c.served.get(p)?;
        let day=self.clock.current_day();
        if c.hospitals.admissions.keep(p) || day-v.day>TERM || !self.person_age_years(p).is_ok_and(|a|a>=18){return None;}
        let terms=self.technology_known_by(&v.request.owner,NETWORK,day-1)
            .then(||self.stay_terms(p,true)).flatten().or_else(||self.stay_terms(p,false))?;
        Some(Referral{signed:day,government:terms.manager!=self.player,
            association:terms.sponsor.as_ref().is_none_or(|a|a.actor!=self.player),terms})
    }
}

impl InitialWorld {
    fn stay_ready(&self,p:&str,f:&Referral)->Option<Terms> {
        if !f.government || !f.association || !(0..=TERM).contains(&(self.clock.current_day()-f.signed)){return None;}
        let price=self.stay_terms(p,f.terms.sponsor.is_some())?;
        (price.manager==f.terms.manager && price.sponsor==f.terms.sponsor && price.market==f.terms.market
            && price.public()<=f.terms.public() && price.supplies()<=f.terms.supplies()).then_some(price)
    }
    pub(in crate::formal_bootstrap) fn review_ward_queue(&mut self,day:i64)->BTreeSet<String>{
        let a=&mut self.character_actions.care.hospitals.admissions;
        a.used.retain(|_,s|day-s.day<=TERM);
        a.waiting.retain(|p,f|day-f.signed<=TERM && self.character.care_needs.contains(p));
        a.present.clear();
        let c=&self.character_actions.care;
        if c.hospitals.rooms.is_empty(){return BTreeSet::new();}
        let units=&self.ai_calendar.days[((day-1)%TERM) as usize].taxes;
        let mut candidates=BTreeMap::new();
        let mut offers=vec![];
        for (p,v) in &c.served {
            let center=&v.request.center;
            if !c.hospitals.rooms.contains_key(center) {continue;}
            let Some(n)=self.macro_economy.local.get(center) else{continue};
            let due=units.contains(&n.unit);
            let f=if let Some(f)=c.hospitals.admissions.waiting.get(p){f.clone()}
                else if p!=&self.player && (due || day-v.day==2) {
                    let Some(f)=self.stay_offer(p) else{continue};
                    offers.push((p.clone(),f.clone()));f
                } else {continue};
            if !due || self.stay_ready(p,&f).is_none(){continue;}
            let key=(v.day,f.signed,p.clone());
            let slot=candidates.entry(center.clone()).or_insert_with(||key.clone());
            if key<*slot {*slot=key;}
        }
        self.character_actions.care.hospitals.admissions.waiting.extend(offers);
        candidates.into_values().map(|(_,_,p)|p).collect()
    }

    pub(in crate::formal_bootstrap::ai::clinic) fn ward_hours(&mut self,local:&mut BTreeMap<String,LocalInputs>,people:&BTreeSet<String>,day:i64){
        let c=&self.character_actions.care;
        let mut present=BTreeSet::new();
        for p in people {
            let Some(v)=c.served.get(p) else{continue};
            let r=&v.request;
            let Some(d)=self.administrative_market_book().and_then(|b|b.fixed_residence_district(&r.pool)) else{continue};
            let Some(input)=local.get_mut(&r.center) else{continue};
            let Some(node)=self.macro_economy.local.get(&r.center) else{continue};
            let left=input.hours-node.worked_hours;
            if input.classes[2].is_finite() && left.is_finite() && left*input.classes[2].clamp(0.,1.)>=SHIFT as f64
                && input.resources.civil_budget(d).is_some_and(|h|h.is_finite() && *h>=SHIFT as f64)
                && !self.work.factory_staff.get(p).is_some_and(|b|b.end==day*MINUTES_PER_DAY){present.insert(p.clone());}
        }
        self.character_actions.care.hospitals.admissions.present=present;
    }
    pub(in crate::formal_bootstrap::ai) fn stay_tender(&self,owner:&str,center:&str)->Option<Stay>{
        let c=&self.character_actions.care;
        let a=&c.hospitals.admissions;
        let day=self.clock.current_day();
        if a.used.values().any(|s|s.center==center && s.day==day){return None;}
        a.present.iter().find_map(|p|{
            let r=&c.served.get(p)?.request;
            if r.owner!=owner || r.center!=center {return None;}
            let mut f=a.waiting.get(p)?.clone();
            f.terms=self.stay_ready(p,&f)?;
            Some(Stay{patient:p.clone(),center:center.into(),day,referral:f})
        })
    }
    pub(in crate::formal_bootstrap::ai) fn pay_stay(&mut self,stay:Stay,limit:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<i64>{
        let p=&stay.patient;
        let c=&self.character_actions.care;
        let Some(v)=c.served.get(p) else{return Ok(0)};
        let r=&v.request;
        let day=stay.day;
        let t=&stay.referral.terms;
        let bill=t.public();
        if bill>limit || self.discretionary_cash(&r.owner)<bill
            || c.served.iter().any(|(_,v)|v.request.center==stay.center && v.day==day)
            || self.stay_tender(&r.owner,&stay.center).is_none_or(|s|s.patient!=*p || s.referral.terms!=*t || s.day!=day){return Ok(0);}
        let Some(district)=self.care_labor(local,&stay.center,&r.pool,2,SHIFT) else{return Ok(0)};
        let payer=self.ledger.treasury_account(&r.owner)?;
        let supplies=if let Some(a)=&t.sponsor {Ledger::org_fund_account_id(&OrgId::new(&a.id)?)}else{payer.clone()};
        let worker=self.ledger.opening_class_account(&stay.center,2)?;
        let seller=Ledger::market_account_id(&t.market);
        let unit=self.macro_economy.local[&stay.center].unit.clone();
        let key=stay.batch(v);
        let ids=stay.ids(v);
        if self.ledger.has_payment_batch(&key){return Ok(0);}
        let legs=[PaymentLeg{id:&ids[0],from:&payer,to:&worker,amount:t.wages,kind:"wage",reference:&r.pool},
            PaymentLeg{id:&ids[1],from:&supplies,to:&seller,amount:t.materials[0],kind:"goods",reference:"soap"},
            PaymentLeg{id:&ids[2],from:&supplies,to:&seller,amount:t.materials[1],kind:"goods",reference:"cotton_cloth"}];
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&unit,&stay.center,&[("soap",SHIFT),("cotton_cloth",SHIFT)],|fees|{
            if fees!=t.materials.as_slice(){return Err(invalid("ward supplies repriced"));}
            ledger.with_market_seller(&t.market,|l|l.batch_payment(&key,&legs,day*MINUTES_PER_DAY,&BTreeMap::new()))
        })?;
        let n=self.macro_economy.local.get_mut(&stay.center).unwrap();
        n.post_public_instruction(t.wages)?;
        *district-=SHIFT as f64;
        n.worked_hours+=SHIFT as f64;
        let a=&mut self.character_actions.care.hospitals.admissions;
        a.waiting.remove(p);
        a.used.insert(p.clone(),stay);
        Ok(bill)
    }
}

impl InitialWorld {
    pub(super) fn referral_actions(&self)->Vec<(String,String)> {
        let c=&self.character_actions.care;
        let a=&c.hospitals.admissions;
        let mut rows=vec![];
        if let Some(f)=self.stay_offer(&self.player){
            let note=f.terms.sponsor.as_ref().map_or("全额公费".into(),|s|format!("向{}披露本次转诊，互助会承担用品{}分",s.id,f.terms.supplies()));
            rows.push((format!("本人申请本地短住八小时，{note}，公费上限{}分。等候四周，可撤回。",f.terms.public()),
                format!("apply:{}",f.terms.code())));
        }
        for (p,f) in &a.waiting {
            let t=&f.terms;
            let own=p==&self.player;
            let public=t.manager==self.player;
            let sponsor=t.sponsor.as_ref().is_some_and(|s|s.actor==self.player);
            if !own && !public && !sponsor {continue;}
            let Some(v)=c.served.get(p) else{continue};
            let key=format!("{}:{}:{}",p,f.signed,t.code());
            let title=format!("{} · 第{}日到期 · 公费{}分{}",v.request.center,f.signed+TERM,t.public(),
                t.sponsor.as_ref().map_or(String::new(),|s|format!("，{}用品{}分",s.id,t.supplies())));
            if own {rows.push((format!("{title} · 撤回本人短住申请"),format!("drop:{key}")));}
            if !public && !sponsor{continue;}
            let Some(price)=self.stay_terms(p,t.sponsor.is_some()) else{continue};
            if price.manager!=t.manager || price.sponsor!=t.sponsor {continue;}
            rows.push((format!("{title} · 拒绝或撤回本单"),format!("drop:{key}")));
            if (public && !f.government)||(sponsor && !f.association){
                rows.push((format!("{title} · 签署一次转诊分担上限"),format!("approve:{key}")));
            }
        }
        rows
    }

    pub(super) fn sign_referral(&mut self,key:&str)->io::Result<String>{
        if let Some(code)=key.strip_prefix("apply:"){
            let f=self.stay_offer(&self.player).filter(|f|f.terms.code()==code).ok_or_else(||invalid("照护协议已变"))?;
            self.character_actions.care.hospitals.admissions.waiting.insert(self.player.clone(),f);
            return Ok("已登记转诊，尚未预占病床或扣款".into());
        }
        let a=&mut self.character_actions.care.hospitals.admissions;
        let (verb,code)=key.split_once(':').ok_or_else(||invalid("缺少授权"))?;
        let p=a.waiting.iter().find_map(|(p,f)|(format!("{}:{}:{}",p,f.signed,f.terms.code())==code)
            .then(||p.clone())).ok_or_else(||invalid("转诊已变"))?;
        if verb=="drop" {
            a.waiting.remove(&p);
            let day=self.clock.current_day();
            if self.character_actions.care.served.get(&p).is_some_and(|v|day-v.day>TERM){
                self.character_actions.care.served.remove(&p);
            }
            return Ok("本次转诊已撤回".into());
        }
        let f=a.waiting.get_mut(&p).unwrap();
        if self.player==f.terms.manager {f.government=true;} else {f.association=true;}
        Ok("已签限额，仍须到场并排到带薪班次".into())
    }

    pub(in crate::formal_bootstrap::ai::clinic) fn validate_stays(&self)->io::Result<()> {
        let c=&self.character_actions.care;
        let h=&c.hospitals;
        let a=&h.admissions;
        let now=self.clock.current_day();
        let bad=||invalid("invalid public ward referral or charges");
        let mut beds=BTreeSet::new();
        for (p,f,end) in a.waiting.iter().map(|(p,f)|(p,f,now)).chain(a.used.iter().map(|(p,s)|(p,&s.referral,s.day))){
            let v=c.served.get(p).ok_or_else(bad)?;
            let r=&v.request;
            let w=h.rooms.get(&r.center).ok_or_else(bad)?;
            let t=&f.terms;
            if !(v.day..=now).contains(&f.signed) || w.order.owner!=r.owner || w.order.pool!=r.pool || w.accepted.as_ref().is_none_or(|(d,_)|*d>f.signed)
                || !(1..=TERM).contains(&(f.signed-v.day)) || !(f.signed..=now).contains(&end) || end-f.signed>TERM
                || t.manager==*p || !self.identities.contains_key(&t.manager) || t.market.is_empty()
                || t.wages<=0 || t.wages%SHIFT!=0 || t.materials.iter().any(|&n|n<=0) || t.wages.saturating_add(t.supplies())>MAX_AMOUNT
                || t.sponsor.as_ref().is_some_and(|s|s.actor==*p || s.actor==t.manager || !self.identities.contains_key(&s.actor)
                    || OrgId::new(&s.id).is_err() || !self.technology_known_by(&r.owner,NETWORK,f.signed-1))
                {return Err(bad());}
        }
        for (p,s) in &a.used {
            let v=&c.served[p];
            let r=&v.request;
            let t=&s.referral.terms;
            if !(0..=now).contains(&s.day) || s.patient!=*p || s.center!=r.center || now-s.day>TERM || !s.referral.government || !s.referral.association
                || a.waiting.contains_key(p) || !beds.insert((&s.center,s.day)) || !self.ledger.has_payment_batch(&s.batch(v))
                || c.served.values().any(|other|other.day==s.day && other.request.center==s.center){return Err(bad());}
            let public=format!("account:treasury:{}",r.owner);
            let payer=if let Some(m)=&t.sponsor {Ledger::org_fund_account_id(&OrgId::new(&m.id)?)} else {public.clone()};
            let worker=self.ledger.opening_class_account(&r.center,2)?;
            let seller=Ledger::market_account_id(&t.market);
            for (i,key) in s.ids(v).iter().enumerate(){
                if self.ledger.payment_minute(key)!=Some(s.day*MINUTES_PER_DAY)
                    || !(if i==0 {self.ledger.has_payment(key,&public,&worker,t.wages,"wage",&r.pool)}
                        else {self.ledger.has_payment(key,&payer,&seller,t.materials[i-1],"goods",["soap","cotton_cloth"][i-1])})
                    {return Err(bad());}
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn completed_stays(&self,day:i64)->BTreeSet<String>{
        let c=&self.character_actions.care;
        c.hospitals.admissions.used.iter().filter_map(|(p,s)|{
            let v=c.served.get(p)?;
            (s.day==day-1 && !self.ledger.disputed(&s.batch(v)) && s.ids(v).iter().all(|k|!self.ledger.disputed(k))).then(||p.clone())
        }).collect()
    }
    pub(in crate::formal_bootstrap::ai::clinic) fn network_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(NETWORK){return;}
        let c=&self.character_actions.care;
        for (p,s) in &c.hospitals.admissions.used {
            if let Some(v)=c.served.get(p).filter(|v|v.request.owner==owner){
                if s.referral.terms.sponsor.is_some() && !self.ledger.disputed(&s.batch(v))
                    && s.ids(v).iter().all(|k|!self.ledger.disputed(k)){
                    out.used(NETWORK,s.day,&s.center,1,"人次互助分担短住");
                }
            }
        }
    }
}

impl InitialWorld {
    pub fn public_hospital_status(&self)->Vec<String>{
        let c=&self.character_actions.care;
        let h=&c.hospitals;
        let a=&h.admissions;
        let mut rows=Vec::new();
        let day=self.clock.current_day();
        for (center,w) in &h.rooms {
            if self.current_place(&self.player)!=Some(w.order.place.as_str())
                && !self.government_signatory(&w.order.owner,&self.player){continue;}
            let state=if !self.ward_clear(w) {"停用"} else if w.accepted.is_none() {"待核收"}
                else if a.used.values().any(|s|s.center==*center && s.day==day) {"本期已用"} else {"须候带薪班"};
            let recent=a.used.values().filter(|s|s.center==*center && day-s.day<TERM).count();
            rows.push(format!("{} · {}公立医院 · {}负责 · 第{}日建成 · 短住一床，{}，近四周{}班。仅基础照护。",
                w.order.place,center,w.order.owner,w.day,state,recent));
        }
        if let Some(s)=a.used.get(&self.player){
            let t=&s.referral.terms;
            rows.push(format!("本人第{}日实到八小时 · 公费{}分，互助会{}分。",s.day,t.public(),if t.sponsor.is_some(){t.supplies()}else{0}));
        }
        rows
    }
}
