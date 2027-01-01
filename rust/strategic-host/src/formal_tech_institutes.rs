//! An institute is a government research method. Original teaching invoices
//! belong to the paying works. Only the subsequently signed study is shared.
use super::*;
use crate::{
    formal_ledger::{Ledger,PaymentLeg},formal_macro::LocalInputs,
    formal_population::{development::Course,skill_pipeline::{LESSON_HOURS_PER_DAY,TERM}},
};

const INSTITUTE:&str="university_research_institutes";
const SUBJECTS:[&str;6]=["metric_standards","abrasive_wheels","gauge_blocks","statistical_process_control","public_primary_schools","vocational_education"];

#[derive(Clone,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Placement {
    pool:String, close:i64, course:Course,
}

impl Placement {
    fn tickets(&self)->impl Iterator<Item=String>+'_ {
        self.course.term.iter().filter_map(|t|t.invoice.as_ref()).flat_map(move |i|
            ["pay","paper","coal"].map(move|k|format!("school:{}:{}:{}:{k}",i.payer,self.pool,i.minute)))
    }
}

#[derive(Clone,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Agreement {
    state:String, partner:Placement, topic:String, signed:i64, serial:u64, automatic:bool,
    pub(super) days:Vec<i64>,
}

impl Agreement {
    pub(super) fn parties(&self)->[&str;2] {[&self.state,&self.partner.course.government]}
    fn batch(&self)->String {
        format!("joint:{}:{}:{}:{}:{}:{}:{}:{}:{}",self.state,self.partner.course.government,
            self.partner.close,self.topic,self.signed,self.serial,self.automatic,self.partner.pool,self.partner.course.term.as_ref().and_then(|t|t.invoice.as_ref()).map_or(-1,|i|i.minute))
    }
    fn leg(&self,i:usize)->String {format!("{}:{i}",self.batch())}
    fn shares(&self,cost:i64)->[i64;2] {[cost-cost/2,cost/2]}
    fn wages(&self)->impl Iterator<Item=String>+'_ {
        let site=self.partner.course.term.as_ref().and_then(|t|t.invoice.as_ref()).and_then(|i|i.factory.as_deref());
        self.days.iter().filter_map(move |d|Some(format!("private-wage:{}:{}",site?,d.checked_mul(MINUTES_PER_DAY)?)))
    }
}

impl OwnerResearch {
    pub(super) fn joint(&self)->Option<&Agreement> {
        self.appropriations.get(&self.active.as_ref()?.technology)?.joint.as_ref()
    }
}

impl InitialWorld {
    fn proven_training(&self,p:&Placement,live:bool)->bool {
        p.course.completed_instruction(p.close).is_some_and(|c|c[1])
            && p.course.term.as_ref().and_then(|t|t.invoice.as_ref()).is_some_and(|i|!i.reassigned && i.factory.is_some())
            && self.verified_invoice(&p.pool,&p.course,live).is_some()
    }

    fn teaching_authority(&self,p:&Placement)->Option<&str> {
        let o=self.organization(&p.course.government)?;
        let plant=self.funded_site_base(o.firm.as_deref()?)?;
        let invoice=p.course.term.as_ref()?.invoice.as_ref()?;
        let school=self.administrative_market_book()?;
        if plant.organization()!=o.id || p.pool!=plant.labor_pool || invoice.factory.as_deref()!=Some(plant.site().as_str())
            || school.pool_markets.get(&p.pool)!=Some(&invoice.center)
            || school.portions(&p.pool,&invoice.center,1).len()!=1
            || self.credit_center(plant).ok().as_ref()!=Some(&invoice.center) {return None;}
        let d=self.administration().get(plant.district_id)?;
        d.controlling_government_org_id.as_deref().filter(|_|!d.contested)
    }

    // Keep just the latest qualifying term per host, even after its sponsor
    // has already finished studying vocational education.
    pub(in crate::formal_bootstrap) fn record_industrial_placement(&mut self,pool:&str,day:i64,c:&Course) {
        let p=Placement{pool:pool.into(),close:day,course:c.clone()};
        if !self.proven_training(&p,true) {return;}
        let Some(gov)=self.teaching_authority(&p).map(str::to_owned) else {return};
        if self.political_organization(&gov).is_none() {return;}
        self.technology.research.entry(gov).or_default().affiliated.insert(c.government.clone(),p);
    }

    pub(super) fn institute_receipts(&self)->impl Iterator<Item=String>+'_ {
        self.technology.research.values().flat_map(|s|s.affiliated.values().chain(
            s.appropriations.values().filter_map(|r|r.joint.as_ref().map(|a|&a.partner))).flat_map(Placement::tickets))
            .chain(self.technology.research.iter().flat_map(|(owner,s)|s.appropriations.values()
                .filter_map(move|r|r.joint.as_ref().filter(|a|a.state==*owner)).flat_map(Agreement::wages)))
    }

    fn teaching_spare(&self,pool:&str,day:i64)->bool {
        let claims=self.population.industrial_school_claims(pool,day);
        if self.school_instructors_at(pool)<=claims || self.migration_reserved_at(pool)>0 {return false;}
        let mut adults=0u64;
        for (cohort,def,n) in self.population.cohorts_in(pool) {
            if self.population.cohort_age_at(cohort,def,self.clock)
                .is_some_and(|a|a.youngest>=18 && a.oldest.is_some_and(|hi|hi<=64)) {
                adults=adults.saturating_add(n.saturating_sub(self.service.cohort_serving(pool,cohort)));
                if adults>claims+self.population.reserved_learners(pool,day) {return true;}
            }
        }
        false
    }

    fn partner_operating(&self,gov:&str,p:&Placement)->bool {
        let owner=&p.course.government;
        let Some(org)=self.organization(owner) else {return false};
        let Some(plant)=org.firm.as_deref().and_then(|firm|self.funded_site_base(firm)) else {return false};
        self.teaching_authority(p)==Some(gov)
            && self.finance.private_credit.active_operator(owner)==Some(owner.as_str())
            && self.organization_operating(owner) && !self.enterprises.stopped.contains(&plant.firm())
            && !self.org_registry.allocation.stopped(owner,"production")
    }

    fn partner_present(&self,gov:&str,p:&Placement,day:i64)->bool {
        self.partner_operating(gov,p) && self.organization(&p.course.government)
            .and_then(|o|o.firm.as_deref()).and_then(|f|self.funded_site_base(f))
            .is_some_and(|plant|self.paid_commercial_shift_on(plant,day))
    }

    fn shared_topic(&self,gov:&str,p:&Placement,id:&str)->bool {
        let day=self.clock.current_day();
        if !SUBJECTS.contains(&id) || day<p.close || day-p.close>12*TERM
            || !self.partner_present(gov,p,day) || !self.teaching_spare(&p.pool,day)
            || !self.proven_training(p,true) {return false;}
        let firm=p.course.government.as_str();
        let empty=OwnerResearch::default();
        for owner in [gov,firm] {
            let s=self.technology.research.get(owner).unwrap_or(&empty);
            if !self.can_study(owner,s,id,day,self.clock.current_date().year)
                || self.defer_automatic_study(owner,id) {return false;}
            if id=="public_primary_schools" || id=="vocational_education" {
                if !self.school_research_conditions(owner)[usize::from(id=="vocational_education")] {return false;}
            } else if !self.missing_research(owner,["metric_standards","statistical_process_control"]).contains(id) {
                // This course's own paid placement is the common use case.
                // Do not require a separate general administration project.
                return false;
            }
        }
        if matches!(id,"metric_standards"|"statistical_process_control"|"abrasive_wheels"|"gauge_blocks") {
            let Some(plant)=self.organization(firm).and_then(|o|o.firm.as_deref()).and_then(|f|self.funded_site_base(f)) else {return false};
            if id=="abrasive_wheels" && plant.recipe!="machine_works" {return false;}
            if !plant.inputs.get("steel").is_some_and(|n|*n>0) || !plant.outputs.values().any(|n|*n>0) {return false;}
        }
        true
    }

    // The original host supplies evidence of a real training relationship.
    // Current paid engineering pairs bound places, not the old class size.
    pub(in crate::formal_bootstrap) fn engineering_partners<'a>(&'a self,gov:&'a str)
        ->impl Iterator<Item=(&'a str,u64)>+'a {
        let day=self.clock.current_day();
        self.technology.research.get(gov).into_iter().flat_map(|s|{
            // Signing a joint project consumes the proposal, but the original
            // paid class remains verifiable on the signed agreement.
            s.affiliated.values().chain(s.appropriations.values()
                .filter_map(|r|r.joint.as_ref().map(|a|&a.partner)))
        }).filter_map(move |p|{
                if day<p.close || day-p.close>12*TERM || !self.partner_present(gov,p,day)
                    || !self.proven_training(p,true){return None;}
                let site=p.course.term.as_ref()?.invoice.as_ref()?.factory.as_deref()?;
                let ([_,n],_)=self.paid_training_posts(&p.course.government,&p.pool,site,day)?;
                (n>0).then_some((p.pool.as_str(),n))
            })
    }

    pub(super) fn institute_site(&self,gov:&str)->bool {
        self.clock.current_date().year>=1910 && !self.technology_known_by(gov,INSTITUTE,self.clock.current_day())
            && self.technology.research.get(gov).is_some_and(|s|s.affiliated.values()
                .any(|p|SUBJECTS.iter().any(|id|self.shared_topic(gov,p,id))))
    }

    fn joint_funds(&self,a:&Agreement)->Option<([String;2],String)> {
        let [gov,firm]=a.parties();
        let [public,private]=a.shares(i64::from(self.technologies()[&a.topic].research_days));
        if !self.technology_known_by(gov,INSTITUTE,self.clock.current_day())
            || self.political_successor(gov).is_some() || !self.diplomatic_mandate(gov)
            || self.fiscal_standing(gov).is_some_and(|s|s.under_pressure)
            || self.active_opponent(gov).is_some() || self.patent_request(firm).is_some()
            || self.technology.partnerships.iter().any(|g|self.technology.research.get(g).and_then(OwnerResearch::joint).is_some_and(|other|other.partner.pool==a.partner.pool))
            || !self.shared_topic(gov,&a.partner,&a.topic)
            || a.parties().into_iter().any(|id|self.license_research_stopped(id)
                || self.research_progress(id).is_some() || !self.research_slot_available(id,false)) {return None;}
        let (g,m,budget)=self.research_funding(gov).ok()?;
        let (f,n,cash)=self.research_funding(firm).ok()?;
        (m==n && f!=g && budget/2>=public && cash>=private
            && self.workshop_license_budget(firm)?>=private).then_some(([g,f],m))
    }

    pub(super) fn partnership_quotes(&self,gov:&str)->Vec<(String,String,i64)> {
        let Some(state)=self.technology.research.get(gov) else {return vec![]};
        if state.active.is_some() || state.affiliated.is_empty()
            || !self.technology_known_by(gov,INSTITUTE,self.clock.current_day()) {return vec![];}
        let mut out=Vec::new();
        for (firm,p) in &state.affiliated {
            for topic in SUBJECTS {
                if self.technology.research.get(firm).and_then(|s|s.proposal.as_ref()).is_some_and(|q|
                    q.close==p.close && !self.live_proposal(gov,firm,topic,p.close)) {continue;}
                let a=Agreement{state:gov.into(),partner:p.clone(),topic:topic.into(),signed:self.clock.snapshot().total_minutes,
                    serial:0,automatic:true,days:Vec::new()};
                if self.joint_funds(&a).is_some() {out.push((firm.clone(),topic.into(),p.close));}
            }
        }
        out
    }

    pub(super) fn sign_partnership(&mut self,gov:&str,firm:&str,id:&str,close:i64,personal:bool)->io::Result<()> {
        let bad=||invalid("共研双方授权、厂班、预算或可用研究名额已变化");
        let proposed=self.live_proposal(gov,firm,id,close);
        if !SUBJECTS.contains(&id) || (personal && !self.player_directs(gov)) || !personal && !proposed
            || !proposed && self.technology.research.get(firm).and_then(|s|s.proposal.as_ref()).is_some_and(|q|q.close==close)
            || self.player_directs(firm) && !proposed && (!personal || self.player_research_owner(firm).is_err()) {return Err(bad());}
        let partner=self.technology.research.get(gov).and_then(|s|s.affiliated.get(firm)).filter(|p|p.close==close).ok_or_else(bad)?.clone();
        let signed=self.clock.snapshot().total_minutes;
        let automatic=!personal && !self.open_proposal(firm).is_some_and(|q|q.personal);
        let mut a=Agreement{state:gov.to_owned(),partner,topic:id.into(),signed,serial:0,automatic,days:Vec::new()};
        let (payers,market)=self.joint_funds(&a).ok_or_else(bad)?;
        while self.ledger.has_payment_batch(&a.batch()) {a.serial=a.serial.checked_add(1).ok_or_else(bad)?;}
        let shares=a.shares(i64::from(self.technologies()[id].research_days));
        let tickets=[a.leg(0),a.leg(1)];
        let seller=Ledger::market_account_id(&market);
        let legs=[0,1].map(|i|PaymentLeg{id:&tickets[i],from:&payers[i],to:&seller,amount:shares[i],kind:"research",reference:id});
        self.ledger.with_market_seller(&market,|l|l.batch_payment(&a.batch(),&legs,signed,&BTreeMap::new()))?;
        let start_day=next_full_day(self.clock);
        for (i,owner) in [gov,firm].into_iter().enumerate() {
            let state=self.technology.research.entry(owner.into()).or_default();
            state.active=Some(Project{technology:id.into(),start_day,workshop_required:false});
            state.appropriations.insert(id.into(),Appropriation{payment:tickets[i].clone(),payer:payers[i].clone(),
                market:market.clone(),start_day,joint:Some(a.clone()),trial:None});
        }
        // This specific paid placement can authorize one agreement only.
        self.technology.research.get_mut(gov).unwrap().affiliated.remove(firm);
        self.technology.research.get_mut(firm).unwrap().proposal=None;
        self.technology.partnerships.insert(gov.into());
        Ok(())
    }
    // No name is created for a pool instructor. One adult and a two-hour
    // teaching period leave the market and all overlapping factory scopes.
    pub(in crate::formal_bootstrap) fn reserve_research_posts(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>) {
        self.technology.research_posts.clear();
        for gov in &self.technology.partnerships {
            let Some(s)=self.technology.research.get(gov) else {continue};
            let Some(a)=s.joint() else {continue};
            let pool=&a.partner.pool;
            if day<=s.appropriations[&a.topic].start_day || self.technology.research_posts.contains_key(pool)
                || self.political_successor(gov).is_some() || !self.partner_operating(gov,&a.partner)
                || !self.teaching_spare(pool,day) || !self.proven_training(&a.partner,true)
                || a.parties().iter().any(|id|self.ledger.disputed(&self.technology.research[*id].appropriations[&a.topic].payment))
                {continue;}
            let Some(i)=a.partner.course.term.as_ref().and_then(|t|t.invoice.as_ref()) else {continue};
            let Some(row)=local.get_mut(&i.center) else {continue};
            if row.resources.combine_drivers.contains(pool) || !row.hours.is_finite()
                || row.hours<LESSON_HOURS_PER_DAY as f64 {continue;}
            let Some(book)=self.administrative_market_book() else{continue};
            if book.pool_markets.get(pool)!=Some(&i.center){continue;}
            let Some(h)=row.resources.school_budget(self.teaching_district(pool)) else{continue};
            if !h.is_finite() || *h<LESSON_HOURS_PER_DAY as f64 {continue;}
            *h-=LESSON_HOURS_PER_DAY as f64;
            row.hours-=LESSON_HOURS_PER_DAY as f64;
            self.technology.research_posts.insert(pool.clone(),(day,gov.clone()));
        }
    }


    pub(in crate::formal_bootstrap) fn release_unstaffed_research(&mut self,day:i64)->Vec<String>{
        let absent=self.technology.research_posts.iter().filter_map(|(pool,(at,gov))|{
            let a=self.technology.research.get(gov)?.joint()?;
            (*at==day && !self.partner_present(gov,&a.partner,day)).then(||pool.clone())
        }).collect::<Vec<_>>();
        for pool in &absent {self.technology.research_posts.remove(pool);}
        absent
    }

    pub(in crate::formal_bootstrap) fn research_post(&self,pool:&str,day:i64)->u64 {
        u64::from(self.technology.research_posts.get(pool).is_some_and(|p|p.0==day))
    }

    pub(super) fn end_partnership(&mut self,a:&Agreement,finished:Option<i64>,stop:Option<&str>) {
        self.technology.partnerships.remove(&a.state);
        for owner in a.parties() {
            let s=self.technology.research.get_mut(owner).expect("paired research");
            s.active=None;
            s.autonomous_research_paused=std::mem::take(&mut s.pause_after_project) || stop==Some(owner);
            if let Some(day)=finished {s.completed.insert(a.topic.clone(),day);}
            else {s.appropriations.remove(&a.topic);}
        }
    }

    fn idle_deadline(&self,a:&Agreement)->i64 {
        a.days.last().copied().unwrap_or(self.technology.research[&a.state].appropriations[&a.topic].start_day)+2*TERM
    }

    pub(super) fn partnership_status(&self,a:&Agreement)->String {
        let day=self.clock.current_day();
        let reason=if a.days.last()==Some(&day) {"本日已验收"}
            else if self.political_successor(&a.state).is_some() {"原政府已交接"}
            else if !self.partner_operating(&a.state,&a.partner) {"厂址、管辖、经营权或开工条件不符"}
            else if !self.proven_training(&a.partner,true) || a.parties().iter().any(|id|
                self.ledger.disputed(&self.technology.research[*id].appropriations[&a.topic].payment)) {"原票争议"}
            else if !self.teaching_spare(&a.partner.pool,day) {"缺同池教员"}
            else if !self.partner_present(&a.state,&a.partner,day) {"等待本厂带薪生产"}
            else {"等待下一完整教学班"};
        if a.automatic {format!("{reason} · 连续56日无有效班自动结项，当前截止日 {}",self.idle_deadline(a))}
        else {format!("{reason} · 手签项目保留至完成或主动中止")}
    }

    pub(super) fn close_partnerships(&mut self,day:i64) {
        let active:Vec<_>=self.technology.partnerships.iter().cloned().collect();
        for gov in active {
            let Some(mut a)=self.technology.research.get(&gov).and_then(OwnerResearch::joint).cloned() else {continue};
            let posted=self.technology.research_posts.get(&a.partner.pool)
                .is_some_and(|(at,state)|*at==day && state==&gov);
            if !posted || a.days.last().is_some_and(|&d|d>=day)
                || !self.partner_present(&gov,&a.partner,day) {
                if a.automatic && day>=self.idle_deadline(&a) {
                    self.end_partnership(&a,None,None);
                }
                continue;
            }
            a.days.push(day);
            for owner in a.parties() {
                let s=self.technology.research.get_mut(owner).unwrap();
                s.appropriations.get_mut(&a.topic).unwrap().joint=Some(a.clone());
            }
            if a.days.len()==usize::from(self.technologies()[&a.topic].research_days) {
                self.end_partnership(&a,Some(day),None);
            }
        }
    }

    pub(super) fn verify_joint_leg(&self,owner:&str,id:&str,r:&Appropriation,start:i64,a:&Agreement)->bool {
        let Some(i)=a.parties().iter().position(|&p|p==owner) else {return false};
        let Some(row)=self.technologies().get(id) else {return false};
        let expected=if i==0 {Some(owner)} else {self.organization(owner).and_then(|o|o.firm.as_deref())};
        a.topic==id && SUBJECTS.contains(&id) && expected.is_some() && self.ledger.registered_account_owner(&r.payer)==expected
            && (if i==0 {r.payer==format!("account:treasury:{owner}")} else {a.partner.course.term.as_ref().and_then(|t|t.invoice.as_ref()).is_some_and(|invoice|invoice.payer==r.payer)})
            && a.signed>=0 && a.signed<=self.clock.snapshot().total_minutes
            && start==r.start_day && (start==a.signed/MINUTES_PER_DAY+1 || a.signed%MINUTES_PER_DAY==0 && start==a.signed/MINUTES_PER_DAY)
            && r.payment==a.leg(i) && self.ledger.has_payment_batch(&a.batch())
            && self.ledger.payment_minute(&r.payment)==Some(a.signed)
            && self.ledger.has_payment(&r.payment,&r.payer,&Ledger::market_account_id(&r.market),
                a.shares(i64::from(row.research_days))[i],"research",id)
    }

    pub(super) fn validate_institutes(&self,book:&ResearchBook)->io::Result<()> {
        let bad=||invalid("invalid joint study, teaching schedule or payment");
        let today=self.clock.current_day();
        let mut occupied=BTreeSet::new();
        let mut pools=BTreeSet::new();
        let mut used=BTreeSet::new();
        for (owner,s) in book {
            if let Some(q)=&s.proposal {
                if q.close<TERM || q.close>today || q.minute<q.close*MINUTES_PER_DAY
                    || q.minute>self.clock.snapshot().total_minutes || q.minute/MINUTES_PER_DAY>q.close+12*TERM
                    || q.personal!=q.signer.is_some() || !SUBJECTS.contains(&q.topic.as_str()) || self.technologies().get(&q.topic).is_none_or(|t|t.research_days!=q.days)
                    || self.political_organization(&q.government).is_none()
                    || self.organization(owner).is_none_or(|o|o.firm.is_none())
                    || !q.withdrawn && (s.active.is_some() || s.autonomous_research_paused) {return Err(bad());}
            }
            for (firm,p) in &s.affiliated {
                if !used.insert((firm,p.close)) || self.political_organization(owner).is_none() || firm!=&p.course.government
                    || p.close>today || !self.proven_training(p,false) {return Err(bad());}
            }
            for (topic,r) in &s.appropriations {
                let Some(a)=&r.joint else {continue};
                let [gov,firm]=a.parties();
                let Some(g)=book.get(gov) else {return Err(bad())};
                let Some(f)=book.get(firm) else {return Err(bad())};
                let start=r.start_day;
                if gov==firm || self.political_organization(gov).is_none() || !self.verify_joint_leg(owner,topic,r,start,a)
                    || !self.proven_training(&a.partner,false) || a.partner.close>a.signed/MINUTES_PER_DAY
                    || a.signed/MINUTES_PER_DAY-a.partner.close>12*TERM
                    || g.completed.get(INSTITUTE).is_none_or(|&d|d>a.signed/MINUTES_PER_DAY)
                    || a.days.windows(2).any(|w|w[0]>=w[1]) || a.days.first().is_some_and(|&d|d<=start)
                    || a.days.last().is_some_and(|&d|d>today) {return Err(bad());}
                let required=usize::from(self.technologies()[topic].research_days);
                for partner in [g,f] {
                    let Some(other)=partner.appropriations.get(topic) else {return Err(bad())};
                    if other.start_day!=start || other.market!=r.market || other.joint.as_ref().is_none_or(|b|
                        b.batch()!=a.batch() || b.automatic!=a.automatic || b.days!=a.days || b.partner.pool!=a.partner.pool
                        || !b.partner.tickets().eq(a.partner.tickets())) {return Err(bad());}
                    if let Some(&end)=partner.completed.get(topic) {
                        if a.days.len()!=required || a.days.last()!=Some(&end) {return Err(bad());}
                    } else if a.days.len()>=required || partner.active.as_ref().is_none_or(|p|
                        p.technology!=*topic || p.start_day!=start || p.workshop_required) {return Err(bad());}
                }
                if owner==gov {
                    if !used.insert((&a.partner.course.government,a.partner.close)) || !g.completed.contains_key(topic) && !pools.insert(&a.partner.pool) {return Err(bad());}
                    let invoice=a.partner.course.term.as_ref().and_then(|t|t.invoice.as_ref()).ok_or_else(bad)?;
                    let site=invoice.factory.as_deref().ok_or_else(bad)?;
                    for (&day,ticket) in a.days.iter().zip(a.wages()) {
                        let to=self.ledger.payment_party(&ticket,false).and_then(|o|self.ledger.default_account(o)).ok_or_else(bad)?;
                        let pay=self.ledger.payment(&ticket).ok_or_else(bad)?;
                        if !occupied.insert((&a.partner.pool,day)) || pay.minute!=day*MINUTES_PER_DAY || pay.amount<=0
                            || !self.ledger.has_payment(&ticket,&invoice.payer,to.account_id,pay.amount,"wage",site)
                        {return Err(bad());}
                    }
                }
            }
        }
        Ok(())
    }
}

// A proposal is not a reservation. Only the named firm, term and topic may
// be charged, and only while both institutions still meet the signing tests.
#[derive(Clone,Deserialize,Serialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Proposal {
    pub(super) government:String,
    pub(super) topic:String,
    pub(super) close:i64,
    pub(super) minute:i64,
    pub(super) personal:bool,
    signer:Option<String>,
    withdrawn:bool,
    days:u16,
}

impl Proposal {
    pub(super) fn expiry(&self)->i64 {(self.minute/MINUTES_PER_DAY+TERM).min(self.close+12*TERM)}
}

impl InitialWorld {
    fn placement_owner(&self,firm:&str)->Option<&str> {
        let plant=self.funded_site_base(self.organization(firm)?.firm.as_deref()?)?;
        let district=self.administration().get(plant.district_id)?;
        let gov=district.controlling_government_org_id.as_deref()?;
        (!district.contested && self.technology.research.get(gov)?.affiliated.contains_key(firm)).then_some(gov)
    }

    pub(super) fn open_proposal(&self,firm:&str)->Option<&Proposal> {
        let q=self.technology.research.get(firm)?.proposal.as_ref()?;
        (!q.withdrawn && self.clock.current_day()<=q.expiry()).then_some(q)
    }

    pub(super) fn withdraw_proposals(&mut self,owner:&str) {
        if let Some(q)=self.technology.research.get_mut(owner).and_then(|s|s.proposal.as_mut()) {
            q.withdrawn=true;
        }
        let Some(state)=self.technology.research.get(owner) else {return};
        if state.affiliated.is_empty() {return;}
        let firms:Vec<_>=state.affiliated.keys().cloned().collect();
        for firm in firms {
            if let Some(q)=self.technology.research.get_mut(&firm).and_then(|s|s.proposal.as_mut()) {
                if q.government==owner {q.withdrawn=true;}
            }
        }
    }

    pub(super) fn firm_agreements(&self,firm:&str,personal:bool)->Vec<Proposal> {
        if self.open_proposal(firm).is_some() {return vec![];}
        let Some(gov)=self.placement_owner(firm) else {return vec![]};
        let placement=&self.technology.research[gov].affiliated[firm];
        if !self.technology_known_by(gov,INSTITUTE,self.clock.current_day())
            || !personal && self.technology.research.get(firm).and_then(|s|s.proposal.as_ref())
                .is_some_and(|q|q.close==placement.close) {return vec![];}
        SUBJECTS.into_iter().filter_map(|topic| {
            let minute=self.clock.snapshot().total_minutes;
            let a=Agreement{state:gov.into(),partner:placement.clone(),topic:topic.into(),signed:minute,
                serial:0,automatic:!personal,days:vec![]};
            self.joint_funds(&a)?;
            Some(Proposal{government:gov.into(),topic:topic.into(),close:placement.close,minute,
                personal,signer:personal.then(||self.player.clone()),withdrawn:false,days:self.technologies()[topic].research_days})
        }).collect()
    }

    pub(super) fn submit_institute_proposal(&mut self,firm:&str,q:&Proposal,withdraw:bool)->io::Result<()> {
        let bad=||invalid("本期合作名额、人员、授权或分摊报价已变更");
        if withdraw {
            if self.open_proposal(firm)!=Some(q) {return Err(bad());}
            self.withdraw_proposals(firm);
        } else {
            let fresh=self.firm_agreements(firm,true).into_iter().find(|p|p.topic==q.topic
                && p.government==q.government && p.close==q.close && p.days==q.days && p.expiry()==q.expiry() && p.signer==q.signer).ok_or_else(bad)?;
            self.technology.research.entry(firm.to_owned()).or_default().proposal=Some(fresh);
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn review_industrial_proposal(&mut self,firm:&str,selected:Option<&str>,general:bool,cap:i64)->bool {
        if let Some(q)=self.open_proposal(firm) {return q.expiry()>self.clock.current_day();}
        let Some(q)=self.firm_agreements(firm,false).into_iter().filter(|q|
            i64::from(q.days)/2<=cap && (selected==Some(q.topic.as_str())
                || general))
            .min_by_key(|q|(selected!=Some(q.topic.as_str()),q.days)) else {return false};
        self.technology.research.entry(firm.to_owned()).or_default().proposal=Some(q);
        true
    }

    pub(super) fn live_proposal(&self,gov:&str,firm:&str,topic:&str,close:i64)->bool {
        self.open_proposal(firm).is_some_and(|q|q.government==gov && q.topic==topic && q.close==close
            && (!q.personal || q.signer.as_ref()==Some(&self.player) && self.player_research_owner(firm).is_ok()))
    }

    pub(super) fn proposal_status(&self,firm:&str,q:&Proposal)->&'static str {
        if q.withdrawn {"已撤回"}
        else if self.clock.current_day()>q.expiry() {"已到期"}
        else if self.placement_owner(firm)!=Some(q.government.as_str())
            || self.technology.research[&q.government].affiliated[firm].close!=q.close {"已换届或辖区已变"}
        else if self.research_progress(&q.government).is_some() || !self.research_slot_available(&q.government,false) {"院方名额已占用"}
        else if !self.partnership_quotes(&q.government).iter().any(|(f,id,close)|f==firm && id==&q.topic && *close==q.close) {"资金、生产或师资待复核"}
        else {"等候院方审议"}
    }
}
