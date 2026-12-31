//! A signed application uses the same local roll, subscription and receipt
//! retention as a close. A pending network close always has priority.
use super::*;

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn paid_factory_terms(&self, who:&str)
        -> Option<(String,String,i64,i64,i64,i64)> {
        let b=self.work.factory_staff.get(who)?;
        let center=b.center.as_ref()?;
        let market=self.macro_economy.local.get(center)?;
        let pay=market.factory_worker_pay(who,&b.site,b.end)?;
        let hours=i64::from(pay.hours);
        let wage=pay.private_paid.checked_add(pay.ordinary_paid)?;
        if !self.factory_employee(&b.operator,who) || b.end>self.clock.snapshot().total_minutes
            || market.factory_operator(&b.site,b.end)!=Some(b.operator.as_str())
            || hours==0 || hours*60!=b.end-b.start || wage<=0
            || pay.ordinary_paid!=pay.ordinary_due {return None;}
        let node=self.administrative_market_book()?.nodes.get(center)?;
        if node.unit!=market.unit {return None;}
        // Resident-weighted cost of one day's basic basket at this checkout.
        let mut total=0u128;
        let mut residents=0u128;
        for (a,&n) in market.class_accounts?.iter().zip(&node.population.classes) {
            if let Some(cost)=a.basic_cost_centimes.filter(|&c| c>0 && n>0) {
                total+=u128::from(cost);
                residents+=u128::from(n);
            }
        }
        if residents==0 {return None;}
        let basket=i64::try_from(total.div_ceil(residents)).ok()?;
        Some((b.site.clone(),b.operator.clone(),b.end,hours,wage,basket))
    }

    pub(crate) fn labor_entry(&self,id:&str)->Option<(String,i64,i64,i64)> {
        let net=self.civic_network(network_key(id)?).ok()?;
        let r=&net.registration;
        let c=net.live.get(id)?;
        let day=self.clock.current_day();
        let who=self.player.as_str();
        if r.kind!=OrganizationKind::LaborUnion || r.legality==CivicLegality::Underground
            || c.state!=CivicState::Active || net.pending.is_some() || net.live.len()!=1
            || net.last_day>=day || net.dissent_days!=0 || net.size()>=MAX_ROLL
            || r.charter.daily_capacity==0 || c.members.contains(who)
            || self.current_place(who)!=Some(r.place.as_str()) || !self.civic_signer(who,r)
            || !self.personal_signature_available(who) || self.organization_fund(id)?.reserved!=0 {return None;}
        let (_,employer,end,_,wage,basket)=self.paid_factory_terms(who)?;
        (basket>wage).then_some((employer,end,r.charter.entry_fee,day))
    }

    pub(crate) fn sign_labor_entry(&mut self,id:&str,quote:&(String,i64,i64,i64))->io::Result<()> {
        if self.labor_entry(id).as_ref()!=Some(quote) {return Err(invalid("劳工身份、入会窗口或会费已变更"));}
        let key=network_key(id).ok_or_else(||invalid("unknown chapter"))?;
        let mut net=self.civic_network(key)?.clone();
        let day=quote.3;
        let mut plan=Settlement{batch:format!("civic_day:{key}:{day}"),..Default::default()};
        plan.pay(&self.player,self.personal_fund(&self.player)?,fund_account(id),quote.2,"civic_entry");
        net.live.get_mut(id).unwrap().members.insert(self.player.clone());
        net.last_day=day;
        plan.commit(self,key,net)
    }
}
