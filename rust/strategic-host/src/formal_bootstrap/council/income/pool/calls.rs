//! Calls are made in signed order. A death fixes the amount drawn so far
//! and returns the remainder to that estate, without cancelling other pledges.
use super::*;

pub(super) const MAX_PLEDGES:usize=8;

fn ordinal(key:String,i:usize)->String{
    if i==0{key}else{format!("{key}:{i}")}
}

pub(in crate::formal_bootstrap::council::income) fn key(n:u64,i:usize)->String{
    ordinal(security(n),i)
}

pub(in crate::formal_bootstrap::council::income) fn ticket(n:u64,i:usize,day:i64)->String{
    ordinal(extra(n,day),i)
}

impl Income {
    pub(in crate::formal_bootstrap::council::income) fn guarantees(&self)->impl Iterator<Item=&Guarantee>{
        self.pool.iter().chain(&self.backers)
    }

    pub(super) fn shares(&self,total:i64)->impl Iterator<Item=i64>+'_{
        self.guarantees().scan(total.saturating_sub(self.amount).max(0),|left,p|{
            let amount=(*left).min(p.at_release.unwrap_or(p.cap));
            *left-=amount;
            Some(amount)
        })
    }

    pub(in crate::formal_bootstrap::council::income) fn balances(&self)->impl Iterator<Item=i64>+'_{
        self.guarantees().zip(self.shares(self.payments.values().sum())).map(|(p,used)|
            if p.released.is_some(){0}else{p.cap-used})
    }

    pub(in crate::formal_bootstrap::council::income) fn draw(&self,amount:i64)->impl Iterator<Item=i64>+'_{
        let total=self.payments.values().sum::<i64>();
        self.shares(total+amount).zip(self.shares(total)).map(|(after,before)|after-before)
    }
}

impl InitialWorld {
    pub(super) fn freeze_cover(&mut self,id:&OrgId,q:&PoolQuote)->io::Result<()>{
        let from=self.organization_fund(id.as_str()).ok_or_else(||invalid("缺工会账户"))?.account_id.to_owned();
        let mut holds=vec![(hold(q.n),from,q.base)];
        for (i,p) in q.pledges.iter().enumerate(){
            let wallet=self.ledger.default_account(&p.donor).ok_or_else(||invalid("缺保证人账户"))?;
            holds.push((key(q.n,i),wallet.account_id.to_owned(),p.cap));
        }
        for (i,(k,account,amount)) in holds.iter().enumerate(){
            if let Err(e)=self.ledger.reserve(k,account,*amount){
                for (old,_,a) in holds[..i].iter().rev(){self.ledger.release(old,*a)?;}
                return Err(e);
            }
        }
        let now=self.clock.snapshot().total_minutes;
        let m=self.chamber_mut(id).motions.iter_mut().find(|m|m.number==q.n).unwrap();
        m.income=Some(Income{person:q.person.clone(),site:q.site.clone(),operator:q.operator.clone(),
            enrolled:now,original_end:q.end,wage:q.wage,amount:q.base,lost:None,payments:BTreeMap::new(),
            pool:q.pledges.first().cloned(),backers:q.pledges[1..].to_vec()});
        m.note=format!("工会冻结 {} 分，异业 {} 人保证金冻结 {} 分。尚未给付。旧债、养老和原雇主责任不转移。",
            q.base,q.pledges.len(),q.total());
        Ok(())
    }

    pub(super) fn wants_cover(&self,id:&OrgId,who:&str)->bool{
        if who==self.player || !self.pension_worker(id,who) || self.character_action_busy(who)
            || self.on_regime_strike(who) || self.on_union_strike(who) || self.work.booking(who).is_some()
            || self.org_registry.councils.pension_pauses.contains(who){return false;}
        let Some((_,_,_,_,pay,basket))=self.paid_factory_terms(who) else{return false};
        let Some(food)=self.official_food_allowance(who) else{return false};
        pay<basket && self.ledger.default_account(who).is_some_and(|a|a.cash<food.saturating_mul(28))
    }
}
