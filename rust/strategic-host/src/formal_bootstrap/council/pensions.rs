//! Supplemental savings stay with the named worker. Each mandate pays one
//! match. No renewal, interest, or claim on the statutory factory reserve.
mod volunteers;
use super::*;
use crate::formal_clock::MINUTES_PER_DAY as DAY;
use crate::formal_ledger::Retention;

const TOPIC:&str="old_age_insurance";
fn hold(n:u64)->String{format!("pension-saving:{n}")}
fn receipt(n:u64)->String{format!("pension-match:{n}")}

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Saving {
    union:OrgId, person:String, signed:i64, source:Source, share:i64,
    withdrawn:Option<i64>, released:Option<i64>,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
enum Source {
    Job{job:String,day:i64},
    Factory{site:String,end:i64,payer:String},
}
impl Saving {
    fn balance(&self)->i64{
        if self.released.is_some(){0}else if self.withdrawn.is_some(){self.share}else{2*self.share}
    }
    fn wage(&self,wallet:&str)->String{
        match &self.source{
            Source::Job{job,day}=>format!("work:{day}:{}:{job}",self.person),
            Source::Factory{site,end,..}=>format!("private-wage:{site}:{end}:worker:{wallet}"),
        }
    }
    fn basis(&self,w:&InitialWorld,wallet:&str)->Option<i64>{
        match &self.source{
            Source::Job{job,day}=>{
                if *day<0 || !(0..7).contains(&(self.signed/DAY-*day)){return None;}
                let (_,paid,left)=w.wages.dock_pay(&self.person,job,*day)?;
                if paid<=0 || left!=0 || w.work_opening.manager_job(job).is_some(){return None;}
                let key=self.wage(wallet);
                let payments=w.ledger.personal_receipts(&self.person)
                    .filter(|p|p.incoming && p.kind=="wage" && p.reference==key && p.minute<=self.signed)
                    .try_fold(0i64,|sum,p|sum.checked_add(p.amount))?;
                (payments==paid).then_some(paid)
            }
            Source::Factory{site,end,payer}=>{
                let ticket=self.wage(wallet);
                if *end<0 || !(0..7*DAY).contains(&(self.signed-*end))
                    || w.ledger.payment_minute(&ticket)!=Some(*end){return None;}
                w.ledger.posted_amount(&ticket,payer,wallet,"wage",site)
            }
        }
    }
}

impl InitialWorld{
    // Model the same one-percent contribution as factory insurance, with a
    // one-cent minimum. The union, not the employer, matches from free dues.
    fn pension_quote(&self,id:&OrgId,who:&str)->Option<Saving>{
        let now=self.clock.snapshot().total_minutes;
        let book=&self.org_registry.councils;
        if self.bargaining_agent(id)?==who || !self.organization_has_member(id.as_str(),who)
            || self.current_place(who)!=Some(self.organization(id.as_str())?.place.as_str())
            || !self.pension_worker(id,who) || !(18..65).contains(&self.person_age_years(who).ok()?)
            || book.pension_pauses.contains(who)
            || book.savings.values().any(|s|s.person==who && (now-s.signed<28*DAY
                || s.withdrawn.is_some_and(|t|now-t<28*DAY))){return None;}
        let wallet=self.ledger.default_account(who)?;
        let source=if let Some(job)=self.work.contract(&self.work_opening,who)
            .filter(|j|self.work_opening.manager_job(&j.id).is_none()
                && self.current_place(who)==Some(j.place.as_str()) && !self.enterprises.stopped.contains(&j.employer)){
            let day=(0..7).map(|n|now/DAY-n).find(|&d|d>=0 && self.wages.dock_pay(who,&job.id,d)
                .is_some_and(|(_,paid,left)|left==0 && paid>0 && Some(paid)==job.hours.checked_mul(job.wage_per_hour)))?;
            Source::Job{job:job.id.clone(),day}
        }else{
            let (site,operator,end,_,_,_)=self.paid_factory_terms(who)?;
            let plant=self.organization(&operator)?;
            let payer=self.ledger.default_account(plant.firm.as_deref()?)?.account_id.to_owned();
            if plant.account.as_deref()!=Some(payer.as_str()){return None;}
            Source::Factory{site,end,payer}
        };
        let mut s=Saving{person:who.to_owned(),union:id.clone(),source,signed:now,share:0,withdrawn:None,released:None};
        let pay=s.basis(self,wallet.account_id)?;
        s.share=(pay/100).max(1);
        // The council sits before factory assessment. Keep both employee
        // percentages available on a fresh factory shift, plus older arrears.
        let insurance=&self.enterprises.insurance;
        let pending=if matches!(s.source,Source::Factory{..}) && !insurance.acts.is_empty(){
            2*((pay+99)/100)
        }else{0};
        let protected=insurance.funds.values().flat_map(|rows|rows.values())
            .filter_map(|row|row.liabilities.get(wallet.account_id))
            .flat_map(|bill|bill.owed).try_fold(pending,i64::checked_add)?;
        if pay<=0 || wallet.available.checked_sub(protected)?<s.share || self.free_subscriptions(id)?.1<s.share
            || self.ledger.room_for_receipt(wallet.account_id)?<s.share
            || self.organization_fund(id.as_str())?.denomination!=wallet.denomination
            || self.ledger.disputed(&s.wage(wallet.account_id)){return None;}
        Some(s)
    }
    pub(in crate::formal_bootstrap) fn pension_study_site(&self,owner:&str)->bool{
        OrgId::new(owner).ok().and_then(|id|self.pension_candidate(&id,i64::MAX,true)).is_some()
    }
    pub(super) fn pension_agenda(&self,id:&OrgId)->Option<Measure>{
        if !self.technology_known_by(id.as_str(),TOPIC,self.clock.current_day()){return None;}
        Some(Measure::Pension{limit:self.pension_candidate(id,i64::MAX,true)?.share})
    }
    pub(super) fn check_pension(&self,id:&OrgId,limit:i64)->io::Result<()>{
        if !matches!(self.pension_agenda(id),Some(Measure::Pension{limit:max}) if limit>0 && limit<=max){
            return Err(invalid("补充养老缺少合格在册工薪或未承诺会费"));
        }
        Ok(())
    }
    pub(super) fn follow_pension(&mut self,id:&OrgId,n:u64,day:i64)->io::Result<()>{
        let m=self.motion(id,n)?;
        if day>=m.deadline || !self.same_mandate(id,m){
            return self.close_motion(id,n,Stage::Revoked,"养老授权到期或换届，未扣款");
        }
        if m.stage==Stage::Executing {
            return self.honor_pension_application(id,n);
        }
        if day>=m.implementation_day(){
            let m=self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap();
            m.stage=Stage::Executing;
            m.note="本期一席，须本人签字且当时有未承诺会费。".into();
        }
        Ok(())
    }
    fn pension_opening(&self,id:&OrgId)->Option<(u64,Saving)>{
        let s=self.pension_quote(id,&self.player)?;
        let m=self.organization_motions(id).iter().find(|m|m.stage==Stage::Executing
            && matches!(m.measure,Measure::Pension{limit} if s.share<=limit)
            && self.clock.current_day()<m.deadline && self.same_mandate(id,m))?;
        Some((m.number,s))
    }
    pub fn pension_choices(&self,id:&OrgId)->Vec<(u64,u8,String)>{
        let mut out=Vec::new();
        if !self.personal_signature_available(&self.player) || !self.player_alive(){return out;}
        let book=&self.org_registry.councils;
        if let Some((n,s))=self.pension_opening(id){
            let src=match s.source{Source::Job{job,day}=>format!("{job} 第{day}日"),Source::Factory{site,end,..}=>format!("{site} 第{end}分钟")};
            out.push((n,0,format!("决议 #{n} · {src} · 本期本人冻结 {} 分，工会实配并冻结等额",s.share)));
        }
        if book.savings.values().any(|s|s.person==self.player && s.balance()>0){
            let paused=book.pension_pauses.contains(&self.player);
            out.push((0,if paused{2}else{1},if paused{"恢复本人养老签缴资格，不自动续缴"}else{"暂停本人各会养老签缴，已缴款保留"}.into()));
            if let Some((&n,s))=book.savings.iter().find(|(_,s)|s.person==self.player && s.withdrawn.is_none()
                && s.released.is_none() && self.clock.snapshot().total_minutes-s.signed>=28*DAY){
                out.push((n,3,format!("退出第 #{n} 期 · 解冻本人 {} 分，配补留存，暂停新缴至少四周",s.share)));
            }
        }
        out
    }
    pub fn sign_pension(&mut self,id:&OrgId,n:u64,action:u8,label:&str)->io::Result<String>{
        if !self.pension_choices(id).iter().any(|(k,a,t)|(*k,*a)==(n,action) && t==label){
            return Err(invalid("本期授权、工薪或可用款已变化"));
        }
        let now=self.clock.snapshot().total_minutes;
        if action!=0{
            let book=&mut self.org_registry.councils;
            if action==3{
                let s=book.savings.get_mut(&n).unwrap();
                self.ledger.release(&hold(n),s.share)?;
                s.withdrawn=Some(now);
            }
            if action==2{book.pension_pauses.remove(&self.player);}else{book.pension_pauses.insert(self.player.clone());}
            return Ok(label.to_owned());
        }
        let (_,s)=self.pension_opening(id).unwrap();
        self.post_saving(id,n,s)
    }
    fn post_saving(&mut self,id:&OrgId,n:u64,s:Saving)->io::Result<String>{
        let now=s.signed;
        let from=self.free_subscriptions(id).ok_or_else(||invalid("本期无闲置会费"))?.0;
        let wallet=self.ledger.default_account(&s.person).unwrap().account_id.to_owned();
        let key=hold(n);
        if !self.ledger.corridor_payroll_reserved(&key,&wallet,0) || self.org_registry.councils.savings.contains_key(&n){
            return Err(invalid("本期养老已签"));
        }
        self.ledger.reserve(&key,&wallet,s.share)?;
        if let Err(e)=self.ledger.transfer(&receipt(n),&from,&wallet,s.share,now,"social_benefit",&s.wage(&wallet)){
            self.ledger.release(&key,s.share)?;
            return Err(e);
        }
        self.ledger.add_corridor_security(&key,&wallet,s.share).expect("fresh credit in the worker's original hold");
        let note=format!("已实配 {} 分，个人同额缴存，本期结案。",s.share);
        self.org_registry.councils.savings.insert(n,s);
        self.close_motion(id,n,Stage::Completed,&note)?;
        Ok(note)
    }
}

impl InitialWorld{
    pub fn pension_statement(&self)->Option<String>{
        let mut balance=0;
        let mut due=0;
        let mut paid=0;
        for s in self.org_registry.councils.savings.values().filter(|s|s.person==self.player){
            balance+=s.balance();
            due+=i64::from(s.balance()>0);
            paid+=2*s.share-s.balance();
        }
        if balance==0 && paid==0{return None;}
        let status=if self.org_registry.councils.pension_pauses.contains(&self.player){"暂停签缴"}else{"逐期自愿"};
        Some(format!("本人补充养老 · {status} · 待领 {due} 期 {balance} 分 · 已解冻 {paid} 分（含退出）"))
    }
    pub(super) fn funded_pension(&self,id:&OrgId,before:i64)->Option<u64>{
        self.org_registry.councils.savings.iter().find_map(|(&n,s)|(s.union==*id && s.signed<=before
            && s.withdrawn.is_none_or(|t|t>before) && s.released.is_none_or(|t|t>before)
            && !self.ledger.disputed(&receipt(n))).then_some(n))
    }

    pub(super) fn paired_pension(&self,id:&OrgId,n:u64,minute:i64)->bool{
        self.org_registry.councils.savings.get(&n).is_some_and(|s|s.union==*id && s.signed<=minute
            && s.withdrawn.is_none_or(|t|t>=minute) && s.released.is_none_or(|t|t>=minute))
    }

    pub(in crate::formal_bootstrap) fn estate_savings(&self,person:&str)->i64{
        self.org_registry.councils.savings.values().filter(|s|s.person==person).map(Saving::balance).sum::<i64>()
            + self.estate_guarantees(person) + self.consumer_estate(person)
    }
    pub(in crate::formal_bootstrap) fn release_estate_savings(&mut self,person:&str,minute:i64)->io::Result<()>{
        self.release_estate_guarantees(person,minute)?;
        self.exit_consumer(person)?;
        for (&n,s) in &mut self.org_registry.councils.savings{
            if s.person==person && s.released.is_none(){
                self.ledger.release(&hold(n),s.balance())?;
                s.released=Some(minute);
            }
        }
        self.org_registry.councils.pension_pauses.remove(person);
        Ok(())
    }
    pub(super) fn mature_savings(&mut self,day:i64)->io::Result<()>{
        if self.org_registry.councils.savings.is_empty() || crate::calendar::date_at_day(day).2!=1{return Ok(());}
        let mut first=BTreeMap::new();
        for (&n,s) in &self.org_registry.councils.savings{
            if s.released.is_none() && self.population.death_minute(&s.person).is_none()
                && self.person_age_years(&s.person)?>=65{
                let key=(s.signed,n);
                let current=first.entry(s.person.clone()).or_insert(key);
                *current=key.min(*current);
            }
        }
        for (person,(_,n)) in first{
            let s=self.org_registry.councils.savings.get_mut(&n).unwrap();
            self.ledger.release(&hold(n),s.balance())?;
            s.released=Some(self.clock.snapshot().total_minutes);
            self.org_registry.councils.pension_pauses.remove(&person);
        }
        Ok(())
    }
    pub(super) fn retain_savings(&self,live:&mut Retention){
        for (&n,s) in &self.org_registry.councils.savings{
            live.ids.insert(receipt(n));
            if let Some(wallet)=self.ledger.default_account(&s.person){
                let key=s.wage(wallet.account_id);
                match s.source{
                    Source::Factory{..}=>{live.ids.insert(key);}
                    Source::Job{..}=>{live.references.insert(key);}
                }
            }
        }
    }
    pub(super) fn valid_savings(&self)->bool{
        let book=&self.org_registry.councils;
        let now=self.clock.snapshot().total_minutes;
        let mut dates=BTreeSet::new();
        let mut paid=BTreeSet::new();
        if self.ledger.pension_hold_keys().any(|key|key.strip_prefix("pension-saving:").and_then(|s|s.parse::<u64>().ok())
            .is_none_or(|n|hold(n)!=key || !book.savings.contains_key(&n))){return false;}
        for (&n,s) in &book.savings{
            let Some(wallet)=self.ledger.default_account(&s.person) else{return false};
            let Some(fund)=self.organization_fund(s.union.as_str()) else{return false};
            let day=s.signed/DAY;
            if !(0..=now).contains(&s.signed) || s.share<=0
                || !self.held_before_retirement(s.union.as_str(),TOPIC,day)
                || self.population.death_minute(&s.person).is_some_and(|t|t<s.signed || s.released.is_none_or(|r|r>t))
                || !self.character.age_on(&s.person,day).is_ok_and(|a|(18..65).contains(&a))
                || !s.basis(self,wallet.account_id).is_some_and(|b|b>0 && (b/100).max(1)==s.share)
                || !dates.insert((s.person.as_str(),s.signed))
                || !self.ledger.has_payment(&receipt(n),fund.account_id,wallet.account_id,s.share,"social_benefit",&s.wage(wallet.account_id))
                || self.ledger.payment_minute(&receipt(n))!=Some(s.signed)
                || !self.ledger.corridor_payroll_reserved(&hold(n),wallet.account_id,s.balance())
                || s.withdrawn.is_some_and(|t|t>s.released.unwrap_or(now) || t<0 || t-s.signed<28*DAY)
                || !self.organization_motions(&s.union).iter().any(|m|m.number==n && m.basis==Power::Members && m.stage==Stage::Completed
                    && m.closed==Some(day) && day>=m.implementation_day() && day<m.deadline
                    && matches!(m.measure,Measure::Pension{limit} if limit>=s.share)){return false;}
            if let Some(t)=s.released{
                if !(s.signed..=now).contains(&t){return false;}
                let d=t/DAY;
                if self.population.death_minute(&s.person)!=Some(t){
                    if crate::calendar::date_at_day(d).2!=1 || !self.character.age_on(&s.person,d).is_ok_and(|a|a>=65)
                        || !paid.insert((s.person.as_str(),d)){return false;}
                }
            }
        }
        dates.iter().zip(dates.iter().skip(1)).all(|(&(p,a),&(q,b))|p!=q || b-a>=28*DAY)
            && book.pension_pauses.iter().all(|p|book.savings.values().any(|s|s.person==*p && s.balance()>0))
    }
    pub(super) fn pension_adoption(&self,id:&OrgId,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(TOPIC){return;}
        for (&n,s) in &self.org_registry.councils.savings{
            if s.union==*id{out.used(TOPIC,s.signed/DAY,format!("补充养老决议 #{n}"),s.share,"分会费实配");}
        }
    }
}
