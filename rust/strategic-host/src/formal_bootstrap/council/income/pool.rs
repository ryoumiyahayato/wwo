//! A callable individual guarantee supplements a single new policy. It never
//! takes over an older claim, a pension balance, or an employer liability.
use super::*;
pub(super) mod calls;
use calls::MAX_PLEDGES;

pub(super) const POOL:&str="integrated_social_insurance";
pub(super) fn security(n:u64)->String{format!("worker-guarantee:{n}")}
pub(super) fn extra(n:u64,d:i64)->String{format!("layoff-supplement:{n}:{d}")}

#[derive(Clone,Debug,Eq,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Guarantee {
    pension:u64, pub(super) donor:String, pub(super) site:String, pub(super) end:i64, pub(super) cap:i64,
    pub(super) released:Option<i64>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    at_release:Option<i64>,
}

#[derive(Clone,Debug,Eq,PartialEq)]
pub struct PoolQuote {
    n:u64, operator:String, site:String, end:i64, wage:i64, base:i64,
    pledges:Vec<Guarantee>, deadline:i64, person:String,
}

impl PoolQuote {
    fn total(&self)->i64{self.pledges.iter().map(|p|p.cap).sum()}
    pub fn label(&self)->String{
        format!("本人投保 #{} · {} · 工会先付上限 {} 分，异业 {} 人自愿保证 {} 分 · 第 {} 日届满",
            self.n,self.site,self.base,self.pledges.len(),self.total(),self.deadline)
    }
}

pub(super) fn wage_ticket(site:&str,end:i64,wallet:&str)->String{
    format!("private-wage:{site}:{end}:worker:{wallet}")
}

impl Income {
    pub(super) fn base_left(&self)->i64{(self.amount-self.payments.values().sum::<i64>()).max(0)}
    pub(super) fn called(&self)->i64{(self.payments.values().sum::<i64>()-self.amount).max(0)}
    pub(super) fn pledged(&self)->i64{
        self.balances().sum()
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
            "steelworks"|"blast_furnace"|"copper_smelter"|"ironworks"=>"冶金",
            "preserving"|"meat_processing"|"flour_mill"|"oil_press"=>"食品",
            "thermal_power"=>"电力",
            "cotton_mill"|"wool_mill"=>"纺织",
            "coal_mine"|"iron_mine"|"copper_mine"|"oil_well"=>"采掘",
            "glassworks"|"cement_works"=>"建材",
            "timber_camp"|"sawmill"=>"木材",
            "farm_wheat"|"farm_maize"|"cotton_plantation"|"farm_livestock"=>"农牧",
            "freight_network"=>"运输",
            "paper_mill"=>"造纸",
            "chemical_works"|"oil_refinery"|"coke_works"|"soap_works"=>"化工",
            _=>return None,
        })
    }

    fn insured_wage(&self,person:&str,site:&str,end:i64)->Option<(String,i64)>{
        let key=site.strip_prefix("site:")?;
        let firm=format!("firm:{key}");
        let original=self.enterprise_opening.industry.get(&firm)?.account();
        let wallet=self.ledger.default_account(person)?;
        let ticket=wage_ticket(site,end,wallet.account_id);
        if end<0 || end%MINUTES_PER_DAY!=0 || self.ledger.payment_minute(&ticket)!=Some(end){return None;}
        // Original factory accounts survive receivership. Older certificates
        // may name the organization's account, but still need an exact leg.
        let amount=self.ledger.posted_amount(&ticket,&original,wallet.account_id,"wage",site)
            .or_else(||self.ledger.posted_amount(&ticket,self.ledger.default_account(&firm)?.account_id,wallet.account_id,"wage",site))
            .or_else(||{
                let legacy=self.ledger.default_account(&format!("organization:{key}"))?;
                self.ledger.posted_amount(&ticket,legacy.account_id,wallet.account_id,"wage",site)
            })?;
        (amount>0).then_some((ticket,amount))
    }

    fn pooled_terms(&self,id:&OrgId,person:&str,limit:i64,extra:i64)->Option<PoolQuote>{
        let now=self.clock.snapshot().total_minutes;
        let pension=self.funded_pension(id,now)?;
        if !self.personal_signature_available(person)
            || self.org_registry.councils.sessions.values().flat_map(|b|&b.motions)
                .any(|m|m.stage.binding() && m.income.as_ref().is_some_and(|c|c.person==person)){return None;}
        let (site,operator,end,total)=self.insured_post_for(id,person)?;
        // Only the independently receipted private component is insurable.
        // A separate ordinary wage settlement remains outside this guarantee.
        let (ticket,wage)=self.insured_wage(person,&site,end)?;
        let plant=self.enterprise_opening.industry.get(&site.replacen("site:","firm:",1))?;
        let (active,_,account)=self.industrial_principal(plant)?;
        if active!=operator || self.ledger.posted_amount(&ticket,&account,
            self.ledger.default_account(person)?.account_id,"wage",&site)!=Some(wage){return None;}
        if operator!=site.replacen("site:","organization:",1) || wage>total || !(0..DAYS*MINUTES_PER_DAY).contains(&(now-end)) || self.ledger.disputed(&ticket){return None;}
        let sector=self.insured_sector(&site)?;
        let base=limit.min(self.income_limit_for(id,person)?).min(self.free_subscriptions(id)?.1);
        let mut gap=extra.min(wage.checked_mul(DAYS)?.min(MAX_AMOUNT)-base);
        if gap<=0{return None;}
        let volunteers=self.civic_chapter(id.as_str())?.members.iter().filter_map(|who|{
            let cap=self.guarantee_cap(id,who)?;
            let (other,op,t,_,total,_)=self.paid_factory_terms(who)?;
            if op!=other.replacen("site:","organization:",1) || self.insured_sector(&other)?==sector || self.finance.private_credit.sites.get(&op)
                .is_none_or(|s|s.site!=other || s.operator!=op || s.status!=EnterpriseStatus::Operating)
                || self.org_registry.councils.sessions.values().flat_map(|b|&b.motions)
                    .filter_map(|m|m.income.as_ref()).any(|c|c.guarantees().any(|p|
                        p.donor==*who && now-c.enrolled<28*MINUTES_PER_DAY)){return None;}
            let (proof,paid)=self.insured_wage(who,&other,t)?;
            let plant=self.enterprise_opening.industry.get(&other.replacen("site:","firm:",1))?;
            let (active,_,account)=self.industrial_principal(plant)?;
            if active!=op || self.ledger.posted_amount(&proof,&account,
                self.ledger.default_account(who)?.account_id,"wage",&other)!=Some(paid){return None;}
            if !(0..DAYS*MINUTES_PER_DAY).contains(&(now-t)) || self.ledger.disputed(&proof) || paid>total || cap>(paid/100).max(1){return None;}
            Some(Guarantee{pension,donor:who.clone(),site:other,end:t,cap,released:None,at_release:None})
        });
        let mut pledges=Vec::new();
        for mut pledge in volunteers.take(MAX_PLEDGES){
            pledge.cap=pledge.cap.min(gap);
            gap-=pledge.cap;
            pledges.push(pledge);
            if gap==0{break;}
        }
        if pledges.is_empty(){return None;}
        Some(PoolQuote{n:0,operator,site,end,wage,base,pledges,deadline:0,person:person.into()})
    }

    fn pooled_candidate(&self,id:&OrgId,allow_manual:bool,limit:i64,extra:i64)->Option<PoolQuote>{
        if allow_manual {
            if let Some(q)=self.pooled_terms(id,&self.player,limit,extra){return Some(q);}
        }
        self.civic_chapter(id.as_str())?.members.iter().filter(|who|self.wants_cover(id,who))
            .find_map(|who|self.pooled_terms(id,who,limit,extra))
    }

    pub(in crate::formal_bootstrap) fn pooled_study_site(&self,owner:&str)->bool{
        self.clock.current_date().year>=1942 && OrgId::new(owner).ok().and_then(|id|{
            self.funded_pension(&id,self.clock.snapshot().total_minutes)?;
            self.pooled_candidate(&id,true,MAX_AMOUNT,MAX_AMOUNT)
        }).is_some()
    }
    pub(in crate::formal_bootstrap::council) fn pool_agenda(&self,id:&OrgId)->Option<Measure>{
        if !self.technology_known_by(id.as_str(),POOL,self.clock.current_day()){return None;}
        let q=self.pooled_candidate(id,true,MAX_AMOUNT,MAX_AMOUNT)?;
        Some(Measure::PooledAid{limit:q.base,extra:q.total()})
    }
    pub fn pooled_application(&self,id:&OrgId)->Option<PoolQuote>{
        let m=self.organization_motions(id).iter().find(|m|m.stage==Stage::Executing && m.income.is_none()
            && matches!(m.measure,Measure::PooledAid{..}))?;
        let Measure::PooledAid{limit,extra}=m.measure else{return None};
        if !self.same_mandate(id,m) || self.clock.current_day()+DAYS+1>=m.deadline{return None;}
        let mut q=self.pooled_terms(id,&self.player,limit,extra)?;
        q.n=m.number;
        q.deadline=m.deadline;
        Some(q)
    }
    pub fn take_pooled_cover(&mut self,id:&OrgId,q:&PoolQuote)->io::Result<()>{
        self.ensure_no_incomplete_day()?;
        if self.pooled_application(id).as_ref()!=Some(q){return Err(invalid("工会、异业担保人、本人岗位或保额已变化"));}
        self.freeze_cover(id,q)
    }

    pub(super) fn enroll_volunteer(&mut self,id:&OrgId,n:u64)->io::Result<()>{
        let m=self.motion(id,n)?;
        let Measure::PooledAid{limit,extra}=m.measure else{return Ok(())};
        if m.stage!=Stage::Executing || m.income.is_some() || !self.same_mandate(id,m)
            || self.clock.current_day()+DAYS+1>=m.deadline{return Ok(());}
        let Some(mut q)=self.pooled_candidate(id,false,limit,extra) else{return Ok(())};
        q.n=n;
        q.deadline=m.deadline;
        self.freeze_cover(id,&q)
    }

    pub(in crate::formal_bootstrap::council) fn estate_guarantees(&self,who:&str)->i64{
        self.org_registry.councils.sessions.values().flat_map(|b|&b.motions)
            .filter(|m|m.stage==Stage::Executing).filter_map(|m|m.income.as_ref())
            .flat_map(|c|c.guarantees().zip(c.balances()))
            .filter_map(|(p,a)|(p.donor==who).then_some(a)).sum()
    }

    pub(in crate::formal_bootstrap::council) fn release_estate_guarantees(&mut self,who:&str,minute:i64)->io::Result<()>{
        for b in self.org_registry.councils.sessions.values_mut(){
            for m in b.motions.iter_mut().filter(|m|m.stage==Stage::Executing){
                let Some(c)=m.income.as_mut() else{continue};
                let entry=c.guarantees().zip(c.balances()).enumerate()
                    .find_map(|(i,(p,a))|(p.donor==who && p.released.is_none()).then_some((i,a)));
                let Some((i,left))=entry else{continue};
                if left>0{self.ledger.release(&calls::key(m.number,i),left)?;}
                let p=c.pool.iter_mut().chain(&mut c.backers).nth(i).unwrap();
                p.released=Some(minute);
                p.at_release=Some(p.cap-left);
                m.note="保证人身故，个人余额退入遗产，其他保证与工会原保额继续有效".into();
            }
        }
        Ok(())
    }

    pub(super) fn valid_guarantee(&self,id:&OrgId,m:&Motion,c:&Income)->bool{
        let Measure::PooledAid{extra,..}=m.measure else{return c.pool.is_none() && c.backers.is_empty()};
        let Some(first)=&c.pool else{return false};
        let Some(sector)=self.insured_sector(&c.site) else{return false};
        if c.backers.len()>=MAX_PLEDGES || !self.paired_pension(id,first.pension,c.enrolled)
            || c.operator!=c.site.replacen("site:","organization:",1)
            || !self.insured_wage(&c.person,&c.site,c.original_end).is_some_and(|(_,amount)|amount==c.wage)
            || c.guarantees().any(|p|!(1..=extra).contains(&p.cap)
                || p.at_release.is_some_and(|v|!(0..=p.cap).contains(&v))){return false;}
        let capacity=c.guarantees().map(|p|p.cap).sum::<i64>();
        if capacity>extra || c.amount+capacity>c.wage*DAYS
            || c.called()>c.guarantees().map(|p|p.at_release.unwrap_or(p.cap)).sum::<i64>(){return false;}
        for (i,(p,left)) in c.guarantees().zip(c.balances()).enumerate(){
            let Some(wallet)=self.ledger.default_account(&p.donor) else{return false};
            let Some((_,pay))=self.insured_wage(&p.donor,&p.site,p.end) else{return false};
            let held=if m.stage==Stage::Executing{left}else{0};
            if p.donor==c.person || p.pension!=first.pension || !p.donor.starts_with("person:")
                || p.cap>(pay/100).max(1) || self.insured_sector(&p.site).is_none_or(|other|other==sector)
                || !(0..DAYS*MINUTES_PER_DAY).contains(&(c.enrolled-p.end))
                || !self.ledger.corridor_payroll_reserved(&calls::key(m.number,i),wallet.account_id,held)
                || p.released.is_some_and(|t|t<c.enrolled || t>self.clock.snapshot().total_minutes
                    || self.population.death_minute(&p.donor)!=Some(t))
                || p.at_release.is_some() && (p.released.is_none() || p.at_release!=c.shares(c.payments.values().sum()).nth(i))
                || m.stage==Stage::Executing && self.population.death_minute(&p.donor)!=p.released{return false;}
        }
        true
    }

    pub(super) fn verify_income_day(&self,m:&Motion,c:&Income,day:i64,lost:i64,amount:i64,from:&str,to:&str)->bool{
        let before=c.payments.range(..day).map(|(_,v)|*v).sum::<i64>();
        let base=(c.amount-before).max(0).min(amount);
        let ticket=leg(&c.person,day);
        let reason=purpose(&c.site,lost);
        if base>0 {
            if self.ledger.payment_minute(&ticket)!=day.checked_mul(MINUTES_PER_DAY)
                || !self.ledger.has_payment(&ticket,from,to,base,"crisis_relief",&reason){return false;}
        }else if self.ledger.payment_minute(&ticket).is_some(){return false;}
        let mut covered=base;
        for (i,((p,old),new)) in c.guarantees().zip(c.shares(before)).zip(c.shares(before+amount)).enumerate(){
            let supplement=calls::ticket(m.number,i,day);
            if new==old{
                if self.ledger.payment_minute(&supplement).is_some(){return false;}
                continue;
            }
            let Some(wallet)=self.ledger.default_account(&p.donor) else{return false};
            if self.ledger.payment_minute(&supplement)!=day.checked_mul(MINUTES_PER_DAY)
                || p.released.is_some_and(|t|day*MINUTES_PER_DAY>t)
                || !self.ledger.has_payment(&supplement,wallet.account_id,to,new-old,"crisis_relief",&reason){return false;}
            covered+=new-old;
        }
        covered==amount
    }

    pub(in crate::formal_bootstrap::council) fn valid_guarantees(&self)->bool{
        let mut keys=BTreeSet::new();
        let mut dates=BTreeSet::new();
        for m in self.org_registry.councils.sessions.values().flat_map(|b|&b.motions){
            let Some(c)=&m.income else{continue};
            if c.backers.len()>=MAX_PLEDGES{return false;}
            for (i,p) in c.guarantees().enumerate(){
                if m.stage==Stage::Executing {keys.insert(calls::key(m.number,i));}
                if !dates.insert((&p.donor,c.enrolled)){return false;}
            }
        }
        self.ledger.worker_guarantees().all(|k|keys.contains(k))
            && dates.iter().zip(dates.iter().skip(1)).all(|(&(p,a),&(q,b))|p!=q || b.checked_sub(a).is_some_and(|d|d>=28*MINUTES_PER_DAY))
    }
}
