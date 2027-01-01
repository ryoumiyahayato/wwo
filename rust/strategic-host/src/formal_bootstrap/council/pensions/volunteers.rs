//! A resolution makes one matching payment possible. Each named worker
//! decides separately, with the same protected food reserve as at entry.
use super::*;
use crate::formal_bootstrap::organization_registration::OrganizationRole;

impl InitialWorld {
    pub(in crate::formal_bootstrap::council) fn pension_worker(&self,id:&OrgId,who:&str)->bool{
        self.personal_signature_available(who) && self.eligible_for_civil_work(who)
            && self.regime_office_for(who).is_none() && !self.org_registry.office_held_by(id,who)
            && self.effective_organization_role(id.as_str(),who)==Some(OrganizationRole::Member)
            && !self.appointed_organization_officers().any(|(_,person)|person==who)
    }

    fn volunteer_share(&self,id:&OrgId,who:&str)->Option<Saving>{
        if who==self.player || self.character_action_busy(who) || self.on_regime_strike(who)
            || self.on_union_strike(who) || self.work.booking(who).is_some(){return None;}
        let s=self.pension_quote(id,who)?;
        let days=self.official_food_allowance(who)?.max(1).checked_mul(28)?;
        let free=self.ledger.default_account(who)?.available.checked_sub(days)?;
        // A worker will not commit over one percent of discretionary cash.
        // Require another settled shift before committing long-term savings.
        if free/100<s.share{return None;}
        let prior=match &s.source{
            Source::Job{job,day}=> (1..7).any(|k|*day>=k && self.wages.dock_pay(who,job,*day-k)
                .is_some_and(|(_,paid,left)|paid>0 && left==0)),
            Source::Factory{site,end,..}=>self.work.factory_history.get(who)?.iter().any(|b|
                b.site==*site && b.end<*end && *end-b.end<=7*DAY
                && self.work.factory_staff.get(who).is_some_and(|a|a.operator==b.operator)
                && b.center.as_ref().and_then(|c|self.macro_economy.local.get(c))
                    .and_then(|m|m.factory_worker_pay(who,site,b.end))
                    .is_some_and(|p|p.hours>0 && p.private_paid>0 && p.ordinary_paid==p.ordinary_due)),
        };
        prior.then_some(s)
    }

    // A cross-industry guarantee is separate from pension savings. Require
    // the same two settled watches, cash reserve and voluntary one-percent cap.
    pub(in crate::formal_bootstrap::council) fn guarantee_cap(&self,id:&OrgId,who:&str)->Option<i64>{
        let s=self.volunteer_share(id,who)?;
        matches!(s.source,Source::Factory{..}).then_some(s.share)
    }

    pub(super) fn pension_candidate(&self,id:&OrgId,limit:i64,allow_manual:bool)->Option<Saving>{
        self.bargaining_agent(id)?;
        let roll=&self.civic_chapter(id.as_str())?.members;
        // Prioritize workers with fewer saved periods, then those closer to
        // retirement. A manual opportunity is never consent to the payment.
        roll.iter().filter_map(|person|{
            let s=if person==&self.player{
                if !allow_manual{return None;}
                self.pension_quote(id,person)?
            }else{self.volunteer_share(id,person)?};
            if s.share>limit{return None;}
            let count=self.org_registry.councils.savings.values().filter(|c|c.person==*person).count();
            Some(((count,std::cmp::Reverse(self.person_age_years(person).ok()?),person),s))
        }).min_by(|a,b|a.0.cmp(&b.0)).map(|(_,s)|s)
    }

    pub(super) fn honor_pension_application(&mut self,id:&OrgId,n:u64)->io::Result<()>{
        let m=self.motion(id,n)?;
        let Measure::Pension{limit}=m.measure else{return Ok(())};
        if m.stage!=Stage::Executing || !self.same_mandate(id,m)
            || self.clock.current_day()>=m.deadline{return Ok(());}
        let Some(s)=self.pension_candidate(id,limit,false) else{return Ok(())};
        self.post_saving(id,n,s)?;
        Ok(())
    }
}
