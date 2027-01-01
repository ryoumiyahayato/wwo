//! Unsold copies only, after the local circulation and committed ground
//! bookings. The aircraft, wages and mailed copies clear in one batch.
use super::*;
use crate::formal_bootstrap::technology_v2::MailBag;
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn air_readers(&self,from:&str,to:Option<&str>,day:i64,fee:i64,limit:usize)->Vec<MailBag>{
        let now=day*MINUTES_PER_DAY;
        let mut rows=Vec::new();
        let buyers=self.postal_subscribers();
        if buyers.is_empty(){return rows;}
        for p in self.publications().filter(|p|p.place==from && !p.closed && !p.underground){
            let Some(issue)=p.issues.last() else{continue};
            let date=issue.minute;
            if !(MINUTES_PER_DAY..ISSUE_INTERVAL).contains(&(now-date)) || !self.printed_public_issue(p,date)
                || !self.organization_operating(&p.organization) || self.civic_legality(&p.organization)!=Some(CivicLegality::Legal)
                || self.organization(&p.organization).is_none_or(|o|o.place!=from)
                || !self.personal_signature_available(&p.editor) || self.current_place(&p.editor)!=Some(from){continue;}
            let Some(publisher)=self.organization_fund(&p.organization) else{continue};
            let Some((run,price))=edition(issue,self.technology_known_by(&p.organization,"cheap_press",date/MINUTES_PER_DAY-1)) else{continue};
            let Some(local)=self.character_actions.readings.values().filter(|r|r.publication==p.action_id && r.minute==date)
                .map(|r|r.offset+r.copies).max() else{continue};
            let mut offset=local+self.postal_sold(p.action_id,date);
            for id in &buyers{
                if offset>=run || self.ledger.room_for_receipt(publisher.account_id).unwrap_or(0)<price{break;}
                if id==&p.organization || self.character_actions.post.contains_key(id) || self.current_air_copy(id).is_some()
                    || rows.iter().any(|b:&MailBag|b.reader_org==*id)
                    || !self.technology_known_by(id,POST,date/MINUTES_PER_DAY-1){continue;}
                let Some(address)=self.rural_address(id) else{continue};
                if address==from || to.is_some_and(|a|a!=address)
                    || self.character_location_at(from).polity_id!=self.character_location_at(address).polity_id{continue;}
                let Some(signature)=self.active_coordinator(id) else{continue};
                if signature==p.editor || self.require_coordinator(id,signature).is_err() || !self.personal_signature_available(signature){continue;}
                let Some(reader)=self.organization_members(id).into_iter().find(|m|self.rural_reader(id,m.person,p)) else{continue};
                let Some(target)=self.approved_member_target(id,BUDGET) else{continue};
                let Some((payer,_,net))=self.civic_research_surplus(id) else{continue};
                if price.saturating_add(fee)>target.limit(net) || price<=0 || fee<=0{continue;}
                rows.push(MailBag{publication:p.action_id,issue:date,offset,price,reader_org:id.clone(),reader:reader.person.into(),
                    address:address.into(),signer:signature.into(),payer:payer.to_string(),publisher:publisher.account_id.into(),fee});
                offset+=1;
                if rows.len()==limit{return rows;}
            }
        }
        rows
    }
    pub(super) fn receive_air_copy(&self,id:&str)->Option<&Publication>{
        let (a,batch,i)=self.current_air_copy(id)?;
        let p=self.character_actions.publications.get(&a.publication)?;
        let reader=if batch.starts_with("air-post:"){self.foreign_reader(a,p)}
            else{self.rural_address(id)==Some(a.address.as_str()) && self.rural_reader(id,&a.reader,p)};
        (reader
            && self.printed_public_issue(p,a.issue) && !self.ledger.disputed(&format!("{batch}:copy:{i}"))
            && !self.ledger.disputed(&format!("{batch}:post:{i}"))).then_some(p)
    }
    pub(super) fn validate_air_circulation(&self,batches:&mut BTreeMap<(u64,i64),Vec<(i64,i64)>>)->io::Result<()>{
        let bad=||invalid("航空周刊印量、付款或收件人不符");
        let mut buyers=BTreeSet::new();
        for (a,origin,batch) in self.active_air_copies(){
            let id=&a.reader_org;
            let p=self.character_actions.publications.get(&a.publication).ok_or_else(bad)?;
            let issue=p.issues.iter().find(|r|r.minute==a.issue).ok_or_else(bad)?;
            let day=a.issue/MINUTES_PER_DAY;
            let (run,price)=edition(issue,self.held_before_retirement(&p.organization,"cheap_press",day-1)).ok_or_else(bad)?;
            if !buyers.insert(id) || self.character_actions.post.contains_key(id) || p.underground || p.place!=origin
                || id==&p.organization || a.reader==p.editor || a.signer==p.editor || !self.identities.contains_key(&a.reader)
                || !self.identities.contains_key(&a.signer) || !batch.starts_with("air-post:") && !self.held_before_retirement(id,POST,day-1)
                || !(1..run).contains(&a.offset) || a.price!=price
                || self.organization_fund(id).is_none_or(|v|v.account_id!=a.payer)
                || self.organization_fund(&p.organization).is_none_or(|v|v.account_id!=a.publisher)
                || self.ledger.payment(&a.print_receipt()).is_none_or(|v|v.amount!=issue.paid || v.minute!=a.issue){return Err(bad());}
            batches.get_mut(&(a.publication,a.issue)).ok_or_else(bad)?.push((a.offset,1));
        }
        Ok(())
    }
}
