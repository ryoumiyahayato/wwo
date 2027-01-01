// A three-day claim follows the same named employment term as factory_roll_close.
// The chapter never bills the failed employer and does not discharge wage debt.
use super::*;
mod pool;
use pool::{Guarantee,POOL};
pub use pool::PoolQuote;
use crate::formal_clock::MINUTES_PER_DAY;
use crate::formal_bootstrap::finance::private_credit::EnterpriseStatus;
use crate::formal_ledger::{PaymentLeg,MAX_AMOUNT};

const TOPIC:&str="unemployment_insurance";
const DAYS:i64=3;
fn hold(n:u64)->String{format!("layoff-reserve:{n}")}
fn receipt(n:u64,day:i64)->String{format!("layoff-assistance:{n}:{day}")}
fn leg(person:&str,day:i64)->String{format!("layoff-worker:{person}:{day}")}
fn purpose(site:&str,lost:i64)->String{format!("layoff:{site}:{lost}")}

#[derive(Clone,Debug,Eq,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Income {
    pub(super) person:String, site:String, operator:String, enrolled:i64, original_end:i64,
    wage:i64, amount:i64,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pool:Option<Guarantee>,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    backers:Vec<Guarantee>,
    // Terminal paid watch and court filing date, written only by the removal.
    lost:Option<(i64,i64)>, payments:BTreeMap<i64,i64>,
}

impl Income{
    fn remaining(&self)->i64{self.base_left()+self.pledged()}
    pub(super) fn retain(&self,w:&InitialWorld,n:u64,live:&mut crate::formal_ledger::Retention){
        live.ids.extend(self.payments.keys().map(|&day|receipt(n,day)));
        if self.pool.is_some(){
            for (person,site,end) in std::iter::once((&self.person,&self.site,self.original_end))
                .chain(self.guarantees().map(|p|(&p.donor,&p.site,p.end))){
                if let Some(wallet)=w.ledger.default_account(person){
                    live.ids.insert(pool::wage_ticket(site,end,wallet.account_id));
                }
            }
        }
    }
}

impl InitialWorld {
    fn insured_factory_post(&self,id:&OrgId)->Option<(String,String,i64,i64)>{
        self.insured_post_for(id,&self.player)
    }

    fn insured_post_for(&self,id:&OrgId,person:&str)->Option<(String,String,i64,i64)>{
        if !self.organization_has_member(id.as_str(),person)
            || self.current_place(person)!=Some(self.organization(id.as_str())?.place.as_str()){return None;}
        let (site,operator,end,_,wage,_)=self.paid_factory_terms(person)?;
        let plant=self.finance.private_credit.sites.get(&operator)?;
        (plant.status==EnterpriseStatus::Operating && plant.operator==operator && plant.site==site
            && !self.finance.private_credit.cases.contains_key(&operator)).then_some((site,operator,end,wage))
    }

    fn income_ceiling(&self,id:&OrgId)->Option<i64>{
        self.income_limit_for(id,&self.player)
    }

    fn income_limit_for(&self,id:&OrgId,person:&str)->Option<i64>{
        self.bargaining_agent(id)?;
        let (_,_,_,wage)=self.insured_post_for(id,person)?;
        let (_,_,room)=self.civic_research_surplus(id.as_str())?;
        let dues=format!("organization_dues:{}",id.as_str());
        if room<=0 || !self.ledger.org_fund_receipts(id).any(|r|r.incoming && r.kind=="service_fee"
            && (r.reference=="civic_entry" || r.reference==dues) && !self.ledger.disputed(r.id)){return None;}
        Some(room.min(wage.saturating_mul(DAYS)))
    }

    pub(in crate::formal_bootstrap) fn income_study_site(&self,owner:&str)->bool{
        OrgId::new(owner).ok().and_then(|id|self.income_ceiling(&id)).is_some()
            || self.pooled_study_site(owner)
    }

    pub(super) fn income_agenda(&self,id:&OrgId)->Option<Measure>{
        if !self.technology_known_by(id.as_str(),TOPIC,self.clock.current_day()){return None;}
        Some(Measure::LayoffAid{limit:self.income_ceiling(id)?})
    }

    pub(super) fn check_income_aid(&self,id:&OrgId,limit:i64)->io::Result<()>{
        if !matches!(self.income_agenda(id),Some(Measure::LayoffAid{limit:max}) if limit>0 && limit<=max){
            return Err(invalid("本厂在册工资或可用会费不足"));
        }
        Ok(())
    }

    pub fn income_application(&self,id:&OrgId)->Option<(u64,String,String,i64,i64,i64,i64)>{
        let m=self.organization_motions(id).iter().find(|m|m.stage==Stage::Executing && m.income.is_none()
            && matches!(m.measure,Measure::LayoffAid{..}))?;
        let Measure::LayoffAid{limit}=m.measure else{return None};
        if !self.same_mandate(id,m) || !self.personal_signature_available(&self.player) || self.clock.current_day()+DAYS+1>=m.deadline
            || self.org_registry.councils.sessions.values().any(|s|s.motions.iter().any(|v|v.stage.binding()
                && v.income.as_ref().is_some_and(|c|c.person==self.player))){return None;}
        let (site,operator,end,wage)=self.insured_factory_post(id)?;
        let (_,free)=self.free_subscriptions(id)?;
        Some((m.number,site,operator,end,wage,limit.min(free).min(self.income_ceiling(id)?),m.deadline))
    }

    pub fn take_income_cover(&mut self,id:&OrgId,q:&(u64,String,String,i64,i64,i64,i64))->io::Result<()>{
        if self.income_application(id).as_ref()!=Some(q){return Err(invalid("原厂资格、实薪或会费发生变化"));}
        let from=self.organization_fund(id.as_str()).ok_or_else(||invalid("缺工会账户"))?.account_id.to_owned();
        let cover=Income{person:self.player.clone(),site:q.1.clone(),operator:q.2.clone(),enrolled:self.clock.snapshot().total_minutes,
            original_end:q.3,wage:q.4,amount:q.5,pool:None,backers:Vec::new(),lost:None,payments:BTreeMap::new()};
        self.ledger.reserve(&hold(q.0),&from,q.5)?;
        let m=self.chamber_mut(id).motions.iter_mut().find(|m|m.number==q.0).unwrap();
        m.income=Some(cover);
        m.note=format!("实名工厂一席，准备金 {} 分，限破产解约后连续三日口粮缺口",q.5);
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn withdraw_factory_cover(&mut self,operator:&str)->io::Result<()>{
        let policy=self.org_registry.councils.sessions.iter().find_map(|(id,s)|s.motions.iter().find_map(|m|{
            (m.stage==Stage::Executing && m.income.as_ref().is_some_and(|c|c.person==self.player
                && c.operator==operator && c.lost.is_none())).then(||(id.clone(),m.number))
        }));
        if let Some((id,n))=policy{self.close_motion(&id,n,Stage::Revoked,"本人主动离职，解除原岗保险")?;}
        Ok(())
    }

    // Run only on an actual early removal. Bankruptcy can follow a paid shift
    // in the same close. A lapse, stop order or transfer cannot open a claim.
    pub(in crate::formal_bootstrap) fn record_factory_layoff(&mut self,who:&str,b:&crate::formal_work::FactoryBooking,minute:i64){
        let day=minute/MINUTES_PER_DAY;
        if b.end>minute || minute>=b.end.saturating_add(DAYS*MINUTES_PER_DAY)
            || !self.finance.private_credit.cases.get(&b.operator).is_some_and(|c|c.opened_day==day && c.acquirer.is_none())
            || !self.finance.private_credit.sites.get(&b.operator).is_some_and(|p|p.site==b.site && p.operator==b.operator
                && matches!(p.status,EnterpriseStatus::Administration|EnterpriseStatus::Liquidating|EnterpriseStatus::Closed)){return;}
        if !b.center.as_ref().and_then(|key|self.macro_economy.local.get(key))
            .and_then(|m|m.factory_worker_pay(who,&b.site,b.end)).is_some_and(|p|p.hours>0){return;}
        let Some((id,n))=self.org_registry.councils.sessions.iter().find_map(|(id,s)|s.motions.iter().find_map(|m|{
            let c=m.income.as_ref()?;
            (m.stage==Stage::Executing && c.person==who && c.site==b.site && c.operator==b.operator
                && c.original_end<=b.end && c.enrolled<minute && c.lost.is_none() && day+DAYS<m.deadline
                && self.organization_has_member(id.as_str(),who)).then(||(id.clone(),m.number))
        })) else{return};
        let m=self.chamber_mut(&id).motions.iter_mut().find(|m|m.number==n).unwrap();
        m.income.as_mut().unwrap().lost=Some((b.end,day));
        m.note=format!("第 {day} 日原厂破产解约，次日起核对三日口粮。");
    }
}

impl InitialWorld {
    pub(super) fn release_income(&mut self,id:&OrgId,n:u64)->io::Result<()>{
        if let Some(c)=self.motion(id,n)?.income.as_ref(){
            let left=c.base_left();
            let balances=c.balances().collect::<Vec<_>>();
            if left>0 {self.ledger.release(&hold(n),left)?;}
            for (i,a) in balances.into_iter().enumerate(){
                if a>0{self.ledger.release(&pool::calls::key(n,i),a)?;}
            }
        }
        Ok(())
    }

    fn daily_income_gap(&self,c:&Income)->Option<i64>{
        let person=&c.person;
        let life=self.person_livelihood(person)?;
        let wallet=life.budget?;
        let target=(self.staple_weight_target()-life.food_received_today_milli
            -i64::from(self.pending_public_meal(person).is_some())).saturating_sub(life.food_held_milli);
        // Use the actual shelf quantities and retail rounding. Reserved cash
        // still belongs to the member and is not a second reason for relief.
        let due=self.official_ration_quote(person,target)?.saturating_sub(wallet.cash);
        Some(due.min(MAX_AMOUNT-wallet.cash).min(c.wage).min(c.remaining())).filter(|&n|n>0)
    }

    pub(super) fn follow_income(&mut self,id:&OrgId,n:u64,day:i64)->io::Result<()>{
        let m=self.motion(id,n)?;
        if day>=m.deadline{return self.close_motion(id,n,Stage::Revoked,"保险授权到期，释放余额");}
        if day<m.implementation_day(){return Ok(());}
        let Some(c)=m.income.clone() else{
            if m.stage==Stage::Executing && matches!(m.measure,Measure::PooledAid{..}){
                return self.enroll_volunteer(id,n);
            }
            let m=self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap();
            m.stage=Stage::Executing;
            m.note=if matches!(m.measure,Measure::PooledAid{..}){"在岗一席，本日可亲签。次日起亦受理低薪且口粮现金不足四周的实名自愿申请。"}else{"在岗会员可亲签一席，限原厂破产解约。须在授权期内保留完整三日给付期。"}.into();
            return Ok(());
        };
        let who=&c.person;
        if !self.organization_has_member(id.as_str(),who) || self.character.system.death(who).is_some()
            || self.work.has_contract(who) || self.regime_office_for(who).is_some(){
            return self.close_motion(id,n,Stage::Revoked,"失去资格或已有其他职业，释放余额");
        }
        let Some((_,lost))=c.lost else{
            if day+DAYS>=m.deadline || !self.factory_employee(&c.operator,who)
                || self.work.factory_staff.get(who).is_none_or(|b|b.site!=c.site){
                return self.close_motion(id,n,Stage::Revoked,"无原厂连续在岗或给付期不足，释放余额");
            }
            return Ok(());
        };
        if day<=lost{return Ok(());}
        if self.work.factory_staff.contains_key(who) || self.wages.worked_at_close(who,day)
            || self.work.factory_history.get(who).is_some_and(|v|v.iter().any(|b|b.center.is_some() && b.end>lost*MINUTES_PER_DAY)){
            return self.close_motion(id,n,Stage::Revoked,"已有实班或复工，停止给付");
        }
        if day<=lost+DAYS && !c.payments.contains_key(&day)
            && self.work.booking(who).is_none() && self.eligible_for_civil_work(who)
            && self.current_place(who)==self.organization(id.as_str()).map(|o|o.place.as_str()){
            if let Some(amount)=self.daily_income_gap(&c){
                let account=self.organization_fund(id.as_str()).ok_or_else(||invalid("缺互助基金"))?.account_id.to_owned();
                let to=self.ledger.default_account(who).ok_or_else(||invalid("缺本人账户"))?.account_id.to_owned();
                let ticket=leg(who,day);
                let reason=purpose(&c.site,lost);
                let key=hold(n);
                let base=amount.min(c.base_left());
                let mut legs=Vec::new();
                let mut release=BTreeMap::new();
                if base>0 {
                    legs.push(PaymentLeg{id:&ticket,from:&account,to:&to,amount:base,kind:"crisis_relief",reference:&reason});
                    release.insert(key.as_str(),base);
                }
                let mut calls=Vec::new();
                for (i,(p,due)) in c.guarantees().zip(c.draw(amount)).enumerate(){
                    if due==0{continue;}
                    let donor=self.ledger.default_account(&p.donor).ok_or_else(||invalid("缺保证金账户"))?;
                    calls.push((pool::calls::ticket(n,i,day),pool::calls::key(n,i),donor.account_id.to_owned(),due));
                }
                if calls.iter().map(|r|r.3).sum::<i64>()!=amount-base{return Err(invalid("异业余额与补差不符"));}
                for (supplement,pledge,donor,due) in &calls{
                    legs.push(PaymentLeg{id:supplement,from:donor,to:&to,amount:*due,kind:"crisis_relief",reference:&reason});
                    release.insert(pledge.as_str(),*due);
                }
                self.ledger.batch_payment(&receipt(n,day),&legs,self.clock.snapshot().total_minutes,&release)?;
                let m=self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap();
                let policy=m.income.as_mut().unwrap();
                policy.payments.insert(day,amount);
                m.note=format!("已补 {} 日，余 {} 分",policy.payments.len(),policy.remaining());
            }
        }
        let policy=self.motion(id,n)?.income.as_ref().unwrap();
        if day>=lost+DAYS || policy.remaining()==0{
            let paid=policy.payments.values().sum::<i64>();
            let stage=if paid>0{Stage::Completed}else{Stage::Revoked};
            self.close_motion(id,n,stage,&format!("本次失业保障结束，实付 {paid} 分。余额解冻，续办须另议"))?;
        }
        Ok(())
    }

    pub(super) fn valid_income(&self,id:&OrgId,m:&Motion)->bool{
        let limit=match m.measure{
            Measure::LayoffAid{limit}=>limit,
            Measure::PooledAid{limit,extra} if (1..=MAX_AMOUNT).contains(&extra)
                && self.held_before_retirement(id.as_str(),POOL,m.opened)=>limit,
            _=>return m.income.is_none() && !matches!(m.measure,Measure::PooledAid{..}),
        };
        if m.basis!=Power::Members || !(1..=MAX_AMOUNT).contains(&limit)
            || !self.held_before_retirement(id.as_str(),TOPIC,m.opened)
            || (m.stage.binding() || m.stage==Stage::Completed) && !m.tally.carried(false){return false;}
        let Some(c)=&m.income else{return m.stage!=Stage::Completed};
        let Some(fund)=self.organization_fund(id.as_str()) else{return false};
        let Some(wallet)=self.ledger.default_account(&c.person) else{return false};
        let Some(plant)=self.finance.private_credit.sites.get(&c.operator) else{return false};
        let signed=c.enrolled/MINUTES_PER_DAY;
        if c.enrolled<0 || !c.person.starts_with("person:") || c.site!=plant.site || !m.tally.carried(false)
            || !(m.stage==Stage::Executing || m.stage.finished() && m.stage!=Stage::Rejected)
            || signed<m.implementation_day() || signed+DAYS+1>=m.deadline || c.enrolled>self.clock.snapshot().total_minutes
            || c.original_end<0 || c.original_end%MINUTES_PER_DAY!=0 || c.original_end>c.enrolled
            || c.enrolled-c.original_end>=DAYS*MINUTES_PER_DAY || m.closed.is_some_and(|d|d<signed)
            || !(1..=limit).contains(&c.amount) || !(1..=MAX_AMOUNT).contains(&c.wage)
            || c.amount>c.wage*DAYS || c.payments.len()>DAYS as usize
            || c.payments.values().any(|&v|!(1..=c.wage).contains(&v)) || !self.valid_guarantee(id,m,c)
            || c.pool.is_none() && c.called()!=0
            || m.stage==Stage::Completed && c.payments.is_empty(){return false;}
        let held=if m.stage==Stage::Executing{c.base_left()}else{0};
        if m.stage==Stage::Executing && (c.remaining()==0 && c.guarantees().all(|p|p.released.is_none()) || self.clock.current_day()>=m.deadline)
            || !self.ledger.corridor_payroll_reserved(&hold(m.number),fund.account_id,held){return false;}
        let Some((end,lost))=c.lost else{return c.payments.is_empty()};
        if lost<=signed || lost>m.closed.unwrap_or(self.clock.current_day()) || lost+DAYS>=m.deadline
            || end<c.original_end || end%MINUTES_PER_DAY!=0 || !(0..DAYS).contains(&(lost-end/MINUTES_PER_DAY))
            || !self.finance.private_credit.cases.get(&c.operator).into_iter()
                .chain(self.finance.auctions.sold.iter().map(|(_,case)|case))
                .any(|case|case.organization==c.operator && case.opened_day==lost){return false;}
        if m.stage==Stage::Executing && self.clock.current_day()>=lost+DAYS{return false;}
        if (lost+1..=lost+DAYS).any(|day|
            self.ledger.has_payment_batch(&receipt(m.number,day))!=c.payments.contains_key(&day)){return false;}
        c.payments.iter().all(|(&day,&amount)|{
            day>lost && day<=lost+DAYS && day<=m.closed.unwrap_or(self.clock.current_day())
                && self.ledger.has_payment_batch(&receipt(m.number,day))
                && self.verify_income_day(m,c,day,lost,amount,fund.account_id,wallet.account_id)
        })
    }

    pub(super) fn income_adoption(&self,id:&OrgId,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(TOPIC) && !out.has(POOL){return;}
        for m in self.organization_motions(id){
            let Some(c)=&m.income else{continue};
            let site=format!("失业保障决议 #{}",m.number);
            if c.pool.is_some() {
                if let Some((&day,_))=c.payments.last_key_value().filter(|_|c.called()>0){
                    out.used(POOL,day,site.clone(),c.called(),"分异业实付");
                }else if m.stage==Stage::Executing && c.pledged()>0{
                    out.signed(POOL,c.enrolled/MINUTES_PER_DAY,site.clone(),format!("异业冻结 {} 分，旧保单另付",c.pledged()));
                }
            }
            if let Some((&day,_))=c.payments.last_key_value(){
                out.used(TOPIC,day,format!("{site} · 原保额 {} 分",c.amount),c.amount-c.base_left(),"分累计工会补助");
            }else if m.stage==Stage::Executing{
                out.signed(TOPIC,c.enrolled/MINUTES_PER_DAY,site,format!("在保一席，冻结 {} 分",c.amount));
            }
        }
    }
}
