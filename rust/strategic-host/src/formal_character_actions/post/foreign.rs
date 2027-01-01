//! International copies are sold only from the unsold public run.
//! The local subscription alone never grants permission to import a paper.
use super::*;
use crate::formal_bootstrap::technology_v2::MailBag;
const TARGET:&str="foreign_reading";

impl InitialWorld{
    // Preserve the morning sequence. Only the afternoon offer moves,
    // and the exact signed offset must match sales again at settlement.
    pub(in crate::formal_bootstrap) fn after_domestic_run(&self,bag:&mut MailBag,domestic:&[MailBag])->Option<()>{
        let p=self.character_actions.publications.get(&bag.publication)?;
        let issue=p.issues.last().filter(|i|i.minute==bag.issue)?;
        let (run,_)=edition(issue,self.technology_known_by(&p.organization,"cheap_press",bag.issue/MINUTES_PER_DAY-1))?;
        let count=domestic.iter().filter(|b|b.publication==bag.publication && b.issue==bag.issue).count();
        let offset=bag.offset.checked_add(count as i64)?;
        if offset>=run{return None;}
        bag.offset=offset;
        Some(())
    }
    fn city_recipient(&self,id:&str,place:&str,person:&str,p:&Publication)->bool{
        self.organization(id).is_some_and(|o|o.place==place && o.kind.accepts_members())
            && self.population.partition_at(place).is_some_and(|u|self.population.urban_household_pool(u))
            && self.organization_operating(id) && self.civic_legality(id)==Some(CivicLegality::Legal)
            && person!=p.editor && self.person_home(person)==Some(place) && self.current_place(person)==Some(place)
            && matches!(self.effective_organization_role(id,person),Some(OrganizationRole::Member|OrganizationRole::Coordinator))
            && self.character.system.language(&p.editor).is_some_and(|lang|self.character.system.can_read(person,lang))
    }

    pub(in crate::formal_bootstrap) fn foreign_copy(&self,from:&str,to:&str,day:i64,fee:i64,
        proposal:Option<&str>)->Option<MailBag>{
        let now=day*MINUTES_PER_DAY;
        if fee<=0 || self.character_location_at(from).polity_id?==self.character_location_at(to).polity_id?{return None;}
        for p in self.publications().filter(|p|p.place==from && !p.closed && !p.underground){
            let Some(issue)=p.issues.last() else{continue};
            let date=issue.minute;
            if !(0..ISSUE_INTERVAL).contains(&(now-date)) || !self.printed_public_issue(p,date)
                || !self.organization_operating(&p.organization) || self.civic_legality(&p.organization)!=Some(CivicLegality::Legal)
                || self.organization(&p.organization).is_none_or(|o|o.place!=from)
                || !self.personal_signature_available(&p.editor) || self.current_place(&p.editor)!=Some(from){continue;}
            let Some(seller)=self.organization_fund(&p.organization) else{continue};
            let Some((run,price))=edition(issue,self.technology_known_by(&p.organization,"cheap_press",date/MINUTES_PER_DAY-1)) else{continue};
            let Some(local)=self.character_actions.readings.values().filter(|r|r.publication==p.action_id && r.minute==date)
                .map(|r|r.offset+r.copies).max() else{continue};
            let offset=local+self.postal_sold(p.action_id,date);
            if offset>=run || self.ledger.room_for_receipt(seller.account_id).unwrap_or(0)<price{continue;}
            for (id,_) in self.reading_budgets(){
                if proposal.is_some_and(|who|who!=id) || id==p.organization || self.current_air_copy(id).is_some()
                    || self.character_actions.post.contains_key(id) || self.organization(id).is_none_or(|o|o.place!=to)
                    || self.foreign_spent(id,day)>0 {continue;}
                let Some(buyer)=self.organization_fund(id) else{continue};
                if buyer.denomination!=seller.denomination || buyer.denomination!=crate::formal_ledger::CURRENCY{continue;}
                let Some(signer)=self.active_coordinator(id) else{continue};
                if signer==p.editor || self.require_coordinator(id,signer).is_err() || !self.personal_signature_available(signer)
                    || self.current_place(signer)!=Some(to){continue;}
                let room=self.daily_room(id);
                let limit=if proposal.is_some(){room}else{self.approved_member_target(id,TARGET).map_or(0,|v|v.limit(room))};
                if price.saturating_add(fee)>limit{continue;}
                let Some(reader)=self.organization_members(id).into_iter().find(|m|self.city_recipient(id,to,m.person,p)) else{continue};
                return Some(MailBag{publication:p.action_id,issue:date,offset,price,reader_org:id.into(),reader:reader.person.into(),
                    address:to.into(),signer:signer.into(),payer:buyer.account_id.into(),publisher:seller.account_id.into(),fee});
            }
        }
        None
    }
    pub(super) fn foreign_reader(&self,a:&MailBag,p:&Publication)->bool{
        self.city_recipient(&a.reader_org,&a.address,&a.reader,p)
    }
}
