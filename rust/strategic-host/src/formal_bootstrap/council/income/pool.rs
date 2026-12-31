//! A callable individual guarantee supplements a single new policy. It never
//! takes over an older claim, a pension balance, or an employer liability.
use super::*;

pub(super) const POOL:&str="integrated_social_insurance";
pub(super) fn security(n:u64)->String{format!("worker-guarantee:{n}")}
pub(super) fn extra(n:u64,d:i64)->String{format!("layoff-supplement:{n}:{d}")}

#[derive(Clone,Debug,Eq,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Guarantee {
    pension:u64, pub(super) donor:String, pub(super) site:String, pub(super) end:i64, pub(super) cap:i64,
    pub(super) released:Option<i64>,
}

#[derive(Clone,Debug,Eq,PartialEq)]
pub struct PoolQuote {
    n:u64, operator:String, site:String, end:i64, wage:i64, base:i64,
    guarantee:Guarantee, deadline:i64, person:String,
}

impl PoolQuote {
    pub fn label(&self)->String{
        format!("本人投保 #{} · {} · 工会先付上限 {} 分，异业自愿保证 {} 分 · 第 {} 日届满",
            self.n,self.site,self.base,self.guarantee.cap,self.deadline)
    }
}

pub(super) fn wage_ticket(site:&str,end:i64,wallet:&str)->String{
    format!("private-wage:{site}:{end}:worker:{wallet}")
}

impl Income {
    pub(super) fn base_left(&self)->i64{(self.amount-self.payments.values().sum::<i64>()).max(0)}
    pub(super) fn called(&self)->i64{(self.payments.values().sum::<i64>()-self.amount).max(0)}
    pub(super) fn pledged(&self)->i64{
        self.pool.as_ref().filter(|p|p.released.is_none()).map_or(0,|p|p.cap.saturating_sub(self.called()))
    }
}

impl InitialWorld {
    // Only durable site registrations are used. Different lines producing
    // machine and railway equipment still belong to the same industry.
    fn insured_sector(&self,site:&str)->Option<&'static str>{
        let key=site.strip_prefix("site:")?;
        let plant=self.enterprise_opening.industry.get(&format!("firm:{key}"))?;
        Some(match plant.recipe.as_str(){
            "machine_works"|"railway_works"|"arms_factory"=>"机械",
            "steelworks"|"ironworks"=>"冶金",
            "preserving"|"meat_processing"|"flour_mill"=>"食品",
            "thermal_power"=>"电力",
            "cotton_mill"=>"纺织",
            "paper_mill"=>"造纸",
            "chemical_works"|"oil_refinery"=>"化工",
            _=>return None,
        })
    }

    fn insured_wage(&self,person:&str,site:&str,end:i64)->Option<(String,i64)>{
        let key=site.strip_prefix("site:")?;
        let payer=self.ledger.default_account(&format!("firm:{key}"))?;
        let wallet=self.ledger.default_account(person)?;
        let ticket=wage_ticket(site,end,wallet.account_id);
        if end<0 || end%MINUTES_PER_DAY!=0 || self.ledger.payment_minute(&ticket)!=Some(end){return None;}
        // Original factory accounts survive receivership. Older certificates
        // may name the organization's account, but still need an exact leg.
        let amount=self.ledger.posted_amount(&ticket,payer.account_id,wallet.account_id,"wage",site)
            .or_else(||{
                let legacy=self.ledger.default_account(&format!("organization:{key}"))?;
                self.ledger.posted_amount(&ticket,legacy.account_id,wallet.account_id,"wage",site)
            })?;
        (amount>0).then_some((ticket,amount))
    }

    fn pooled_terms(&self,id:&OrgId)->Option<PoolQuote>{
        let now=self.clock.snapshot().total_minutes;
        let pension=self.funded_pension(id,now)?;
        let (site,operator,end,total)=self.insured_factory_post(id)?;
        // Only the independently receipted private component is insurable.
        // A separate ordinary wage settlement remains outside this guarantee.
        let (ticket,wage)=self.insured_wage(&self.player,&site,end)?;
        let plant=self.enterprise_opening.industry.get(&site.replacen("site:","firm:",1))?;
        let (active,_,account)=self.industrial_principal(plant)?;
        if active!=operator || self.ledger.posted_amount(&ticket,&account,
            self.ledger.default_account(&self.player)?.account_id,"wage",&site)!=Some(wage){return None;}
        if operator!=site.replacen("site:","organization:",1) || wage>total || !(0..DAYS*MINUTES_PER_DAY).contains(&(now-end)) || self.ledger.disputed(&ticket){return None;}
        let sector=self.insured_sector(&site)?;
        let base=self.income_ceiling(id)?.min(self.free_subscriptions(id)?.1);
        let gap=wage.checked_mul(DAYS)?.min(MAX_AMOUNT)-base;
        if gap<=0{return None;}
        let guarantee=self.civic_chapter(id.as_str())?.members.iter().find_map(|who|{
            let cap=self.guarantee_cap(id,who)?.min(gap);
            let (other,op,t,_,total,_)=self.paid_factory_terms(who)?;
            if op!=other.replacen("site:","organization:",1) || self.insured_sector(&other)?==sector || self.finance.private_credit.sites.get(&op)
                .is_none_or(|s|s.site!=other || s.operator!=op || s.status!=EnterpriseStatus::Operating)
                || self.org_registry.councils.sessions.values().flat_map(|b|&b.motions)
                    .filter_map(|m|m.income.as_ref()).any(|c|c.pool.as_ref().is_some_and(|p|
                        p.donor==*who && now-c.enrolled<28*MINUTES_PER_DAY)){return None;}
            let (proof,paid)=self.insured_wage(who,&other,t)?;
            let plant=self.enterprise_opening.industry.get(&other.replacen("site:","firm:",1))?;
            let (active,_,account)=self.industrial_principal(plant)?;
            if active!=op || self.ledger.posted_amount(&proof,&account,
                self.ledger.default_account(who)?.account_id,"wage",&other)!=Some(paid){return None;}
            if !(0..DAYS*MINUTES_PER_DAY).contains(&(now-t)) || self.ledger.disputed(&proof) || paid>total || cap>(paid/100).max(1){return None;}
            Some(Guarantee{pension,donor:who.clone(),site:other,end:t,cap,released:None})
        })?;
        Some(PoolQuote{n:0,operator,site,end,wage,base,guarantee,deadline:0,person:self.player.clone()})
    }

    pub(in crate::formal_bootstrap) fn pooled_study_site(&self,owner:&str)->bool{
        self.clock.current_date().year>=1942 && OrgId::new(owner).ok().and_then(|id|self.pooled_terms(&id)).is_some()
    }
    pub(in crate::formal_bootstrap::council) fn pool_agenda(&self,id:&OrgId)->Option<Measure>{
        if !self.technology_known_by(id.as_str(),POOL,self.clock.current_day()){return None;}
        let q=self.pooled_terms(id)?;
        Some(Measure::PooledAid{limit:q.base,extra:q.guarantee.cap})
    }
    pub fn pooled_application(&self,id:&OrgId)->Option<PoolQuote>{
        let m=self.organization_motions(id).iter().find(|m|m.stage==Stage::Executing && m.income.is_none()
            && matches!(m.measure,Measure::PooledAid{..}))?;
        let Measure::PooledAid{limit,extra}=m.measure else{return None};
        if !self.same_mandate(id,m) || !self.personal_signature_available(&self.player)
            || self.clock.current_day()+DAYS+1>=m.deadline
            || self.org_registry.councils.sessions.values().any(|s|s.motions.iter().any(|v|v.stage.binding()
                && v.income.as_ref().is_some_and(|c|c.person==self.player))){return None;}
        let mut q=self.pooled_terms(id)?;
        q.n=m.number;
        q.deadline=m.deadline;
        q.base=q.base.min(limit);
        q.guarantee.cap=q.guarantee.cap.min(extra);
        Some(q)
    }
    pub fn take_pooled_cover(&mut self,id:&OrgId,q:&PoolQuote)->io::Result<()>{
        self.ensure_no_incomplete_day()?;
        if self.pooled_application(id).as_ref()!=Some(q){return Err(invalid("工会、异业担保人、本人岗位或保额已变化"));}
        let wallet=self.ledger.default_account(&q.guarantee.donor).ok_or_else(||invalid("缺保证人账户"))?.account_id.to_owned();
        let from=self.organization_fund(id.as_str()).ok_or_else(||invalid("缺工会账户"))?.account_id.to_owned();
        let now=self.clock.snapshot().total_minutes;
        self.ledger.reserve(&hold(q.n),&from,q.base)?;
        if let Err(e)=self.ledger.reserve(&security(q.n),&wallet,q.guarantee.cap){
            self.ledger.release(&hold(q.n),q.base)?;
            return Err(e);
        }
        let m=self.chamber_mut(id).motions.iter_mut().find(|m|m.number==q.n).unwrap();
        m.income=Some(Income{person:q.person.clone(),site:q.site.clone(),operator:q.operator.clone(),
            enrolled:now,original_end:q.end,wage:q.wage,amount:q.base,lost:None,payments:BTreeMap::new(),
            pool:Some(q.guarantee.clone())});
        m.note=format!("工会冻结 {} 分，异业保证金冻结 {} 分。尚未给付。旧债、养老和原雇主责任不转移。",q.base,q.guarantee.cap);
        Ok(())
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap::council) fn estate_guarantees(&self,who:&str)->i64{
        self.org_registry.councils.sessions.values().flat_map(|b|&b.motions)
            .filter(|m|m.stage==Stage::Executing).filter_map(|m|m.income.as_ref())
            .filter(|c|c.pool.as_ref().is_some_and(|p|p.donor==who)).map(Income::pledged).sum()
    }

    pub(in crate::formal_bootstrap::council) fn release_estate_guarantees(&mut self,who:&str,minute:i64)->io::Result<()>{
        for b in self.org_registry.councils.sessions.values_mut(){
            for m in b.motions.iter_mut().filter(|m|m.stage==Stage::Executing){
                let Some(c)=m.income.as_mut() else{continue};
                let left=c.pledged();
                let Some(p)=c.pool.as_mut().filter(|p|p.donor==who && p.released.is_none()) else{continue};
                if left>0{self.ledger.release(&security(m.number),left)?;}
                p.released=Some(minute);
                m.note="保证人身故，个人余额退入遗产，工会原保额继续有效".into();
            }
        }
        Ok(())
    }

    pub(super) fn valid_guarantee(&self,id:&OrgId,m:&Motion,c:&Income)->bool{
        let Measure::PooledAid{extra,..}=m.measure else{return c.pool.is_none()};
        let Some(p)=&c.pool else{return false};
        let Some(wallet)=self.ledger.default_account(&p.donor) else{return false};
        let Some((_,pay))=self.insured_wage(&p.donor,&p.site,p.end) else{return false};
        let Some(sector)=self.insured_sector(&c.site) else{return false};
        let held=if m.stage==Stage::Executing{c.pledged()}else{0};
        self.paired_pension(id,p.pension,c.enrolled)
            && c.operator==c.site.replacen("site:","organization:",1)
            && p.donor!=c.person && p.donor.starts_with("person:") && (1..=extra).contains(&p.cap)
            && p.cap<=(pay/100).max(1) && c.called()<=p.cap && c.amount+p.cap<=c.wage*DAYS
            && self.insured_sector(&p.site).is_some_and(|other|other!=sector)
            && self.insured_wage(&c.person,&c.site,c.original_end).is_some_and(|(_,amount)|amount==c.wage)
            && (0..DAYS*MINUTES_PER_DAY).contains(&(c.enrolled-p.end))
            && self.ledger.corridor_payroll_reserved(&security(m.number),wallet.account_id,held)
            && p.released.is_none_or(|t|t>=c.enrolled && t<=self.clock.snapshot().total_minutes
                && self.population.death_minute(&p.donor)==Some(t))
            && (m.stage!=Stage::Executing || self.population.death_minute(&p.donor)==p.released)
            && self.held_before_retirement(id.as_str(),POOL,m.opened)
    }

    pub(super) fn verify_income_day(&self,m:&Motion,c:&Income,day:i64,lost:i64,amount:i64,from:&str,to:&str)->bool{
        let before=c.payments.range(..day).map(|(_,v)|*v).sum::<i64>();
        let base=(c.amount-before).max(0).min(amount);
        let ticket=leg(&c.person,day);
        let supplement=extra(m.number,day);
        let reason=purpose(&c.site,lost);
        if base>0 {
            if self.ledger.payment_minute(&ticket)!=day.checked_mul(MINUTES_PER_DAY)
                || !self.ledger.has_payment(&ticket,from,to,base,"crisis_relief",&reason){return false;}
        }else if self.ledger.payment_minute(&ticket).is_some(){return false;}
        if amount==base{return self.ledger.payment_minute(&supplement).is_none();}
        let Some(p)=&c.pool else{return false};
        let Some(wallet)=self.ledger.default_account(&p.donor) else{return false};
        self.ledger.payment_minute(&supplement)==day.checked_mul(MINUTES_PER_DAY)
            && p.released.is_none_or(|t|day*MINUTES_PER_DAY<=t)
            && self.ledger.has_payment(&supplement,wallet.account_id,to,amount-base,"crisis_relief",&reason)
    }

    pub(in crate::formal_bootstrap::council) fn valid_guarantees(&self)->bool{
        let mut keys=BTreeSet::new();
        let mut dates=BTreeSet::new();
        for m in self.org_registry.councils.sessions.values().flat_map(|b|&b.motions){
            let Some(c)=&m.income else{continue};
            let Some(p)=&c.pool else{continue};
            if m.stage==Stage::Executing {keys.insert(security(m.number));}
            if !dates.insert((&p.donor,c.enrolled)){return false;}
        }
        self.ledger.worker_guarantees().all(|k|keys.contains(k))
            && dates.iter().zip(dates.iter().skip(1)).all(|(&(p,a),&(q,b))|p!=q || b.checked_sub(a).is_some_and(|d|d>=28*MINUTES_PER_DAY))
    }
}
