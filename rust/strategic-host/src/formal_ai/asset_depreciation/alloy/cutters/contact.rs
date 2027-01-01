use super::*;
// Four intervals of 27 days span the 105-day abrasive-wheels study.
const STEP:i64=27;
const N:usize=5;
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Contact{key:String,day:i64,issue:Option<Receipt>,qualified:bool}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt{shift:String,payment:String,amount:i64,army:String}
pub(super) struct Issue{ahead:i64,left:i64,contact:Contact}
impl Contact{
    pub(super) fn receipts(&self)->Vec<String>{
        self.issue.as_ref().map_or_else(Vec::new,|r|vec![r.shift.clone(),r.payment.clone()])
    }
}
impl InitialWorld {
    fn cutter_ready(&self,owner:&str,day:i64)->bool{
        ["abrasive_wheels","machine_tools"].iter().all(|id|self.technology_known_by(owner,id,day-1))
    }
    fn cutter_observe(&mut self,owner:String,mut s:Contact){
        if self.research_committed_from(&owner,TECH).is_some() || self.technology_known_by(&owner,TECH,s.day-1){return;}
        s.qualified=self.cutter_ready(&owner,s.day);
        let rows=self.technology_v2.alloy.cutters.samples.entry(owner).or_default();
        if (!s.qualified && !rows.is_empty()) || rows.iter().any(|r|r.key==s.key)
            || rows.iter().filter(|r|r.qualified).count()>=N
            || rows.last().is_some_and(|r|s.day-r.day<STEP){return;}
        rows.push(s);
    }
    pub(super) fn cutter_contact(&mut self,key:&str,day:i64){
        let l=&self.technology_v2.alloy.cutters.closed[key];
        let Some(m)=self.funded_site_base(&l.maker) else{return};
        self.cutter_observe(m.organization(),Contact{key:key.into(),day,issue:None,qualified:false});
    }

    pub(in super::super) fn tag_cut_issue(&mut self,owner:&str,d:AdminId,firm:&str,day:i64,ahead:i64,n:i64,amount:i64){
        if n<2 || self.research_committed_from(owner,TECH).is_some() || self.technology_known_by(owner,TECH,day){return;}
        let book=&self.technology_v2.alloy;
        let Some(bid)=book.delivered.get(firm) else{return};
        let Some((k,l))=book.cutters.closed.iter().find(|(_,p)|p.buyer==firm && p.gov==owner
            && p.job.as_ref().is_some_and(|j|j.part.day==bid.day && (1..=TERM).contains(&(day-j.day)))) else{return};
        let Some(p)=self.funded_site_base(firm) else{return};
        if p.recipe!="arms_factory" || p.district_id!=d || l.receipts().iter().any(|r|self.ledger.disputed(r)){return;}
        let minute=day*MINUTES_PER_DAY;
        let Some(shift)=[p.production_payment_reference(minute),format!("private-wage:{}:{minute}",p.site())]
            .into_iter().find(|key|shift_present(&self.ledger,p,day as u32,key)) else{return};
        let r=Receipt{shift,payment:format!("arsenal:{day}:{firm}:machinery"),amount,army:String::new()};
        let contact=Contact{key:k.clone(),day,issue:Some(r),qualified:false};
        self.technology_v2.alloy.cutters.today.entry((owner.into(),d)).or_insert(Issue{ahead,left:n,contact});
    }
    pub(in super::super) fn draw_cut_issue(&mut self,owner:&str,d:AdminId,army:&str,n:i64){
        let Some(w)=self.technology_v2.alloy.cutters.today.get_mut(&(owner.into(),d)) else{return};
        let old=n.min(w.ahead);
        w.ahead-=old;
        let draw=w.left.min(n-old);
        w.left-=draw;
        let r=w.contact.issue.as_mut().unwrap();
        if draw>=2 && r.army.is_empty(){r.army=army.into();}
    }
    pub(in super::super) fn close_cut_issues(&mut self){
        for ((owner,d),w) in std::mem::take(&mut self.technology_v2.alloy.cutters.today){
            let s=w.contact;
            let r=s.issue.as_ref().unwrap();
            let Some(a)=self.armies().get(&r.army) else{continue};
            if s.day!=self.clock.current_day() || a.government!=owner || a.ordnance.last_day!=Some(s.day)
                || self.deployed_district(a)!=Some(d) || !self.home_commands_army(a)
                || self.army_pattern_equipment(&r.army).is_none_or(|(_,n)|n<2)
                || a.effective_composition().artillery==0
                || a.ordnance.equipment_milli.get("steel").copied().unwrap_or(0)<30
                || s.receipts().iter().any(|k|self.ledger.disputed(k))
                || !self.valid_cut_contact(&owner,&s){continue;}
            self.cutter_observe(owner,s);
        }
    }
    fn valid_cut_contact(&self,owner:&str,s:&Contact)->bool{
        let Some(l)=self.technology_v2.alloy.cutters.closed.get(&s.key) else{return false};
        let Some(j)=&l.job else{return false};
        if !(1..=self.clock.current_day()).contains(&s.day){return false;}
        let Some(r)=&s.issue else{return s.day==j.day && self.funded_site_base(&l.maker).is_some_and(|m|m.organization()==owner)};
        let Some(p)=self.funded_site_base(&l.buyer) else{return false};
        let Some(payer)=self.ledger.default_account(owner) else{return false};
        let market=Ledger::market_account_id(&self.macro_economy.markets()[&p.polity].id);
        owner==l.gov && (1..=TERM).contains(&(s.day-j.day)) && p.recipe=="arms_factory"
            && !r.army.is_empty() && r.amount>0 && r.payment==format!("arsenal:{}:{}:machinery",s.day,l.buyer)
            && self.enterprises.lines.get(&l.buyer).and_then(|x|x.method_on(s.day)).is_some_and(|m|m.id=="arms_factory.field_sets")
            && shift_present(&self.ledger,p,s.day as u32,&r.shift)
            && self.ledger.payment_minute(&r.payment)==Some(s.day*MINUTES_PER_DAY)
            && self.ledger.has_payment(&r.payment,payer.account_id,&market,r.amount,"purchase",&l.buyer)
    }
    pub(super) fn validate_cut_contacts(&self)->io::Result<()>{
        for (owner,v) in &self.technology_v2.alloy.cutters.samples{
            let mut seen=BTreeSet::new();
            if v.is_empty() || v.len()>N+1 || v.iter().filter(|s|s.qualified).count()>N
                || v.windows(2).any(|r|r[1].day.saturating_sub(r[0].day)<STEP)
                || v.iter().enumerate().any(|(i,s)|!seen.insert(&s.key) || !self.valid_cut_contact(owner,s)
                    || !s.qualified && i!=0 || s.qualified!=self.cutter_ready(owner,s.day)
                    || self.research_committed_from(owner,TECH).is_some_and(|d|d<s.day)){
                return Err(invalid("刀具返修或军械领用样本不符"));
            }
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn cutter_mastered(&self,owner:&str,id:&str,day:i64)->bool{
        id==TECH && self.technology_v2.alloy.cutters.samples.get(owner).is_some_and(|v|
            v.iter().filter(|s|s.qualified && s.day<=day).count()==N)
    }
    pub(in crate::formal_bootstrap) fn cutter_site(&self,owner:&str)->bool{
        let c=&self.technology_v2.alloy.cutters;
        c.samples.get(owner).is_some_and(|v|v.iter().any(|s|c.closed.get(&s.key).is_some_and(|l|
            s.receipts().iter().chain(l.receipts().iter()).all(|id|!self.ledger.disputed(id))
                && (s.issue.is_some() || self.funded_site_base(&l.maker).is_some_and(|p|
                    self.maintenance_principal(p)==Some((owner.into(),p.firm()))
                        && self.enterprises.lines.get(&l.maker).and_then(|m|m.state.operating_id())
                            .is_some_and(|id|METHODS.contains(&id)))))))
    }
    pub(in crate::formal_bootstrap) fn cutter_record(&self,owner:&str,day:i64)->bool{
        self.technology_v2.alloy.cutters.samples.get(owner).and_then(|v|v.first()).is_some_and(|s|s.day<=day)
    }
    pub(in crate::formal_bootstrap) fn cutter_evidence(&self,owner:&str)
        ->Option<(&'static str,usize,u32,(&'static str,&'static str))>{
        let v=self.technology_v2.alloy.cutters.samples.get(owner)?;
        let last=v.last()?;
        let label=if !last.qualified{"返修后军械实领，待补前置"}
            else if last.issue.is_some(){"返修后军械实领"}else{"本厂刀片返修实耗"};
        Some((TECH,v.iter().filter(|s|s.qualified).count().max(1),last.day as u32,(label,"批")))
    }
    pub(in crate::formal_bootstrap) fn pending_cutters(&self,owner:&str,id:&str,day:i64)->bool{
        id==TECH && self.cutter_evidence(owner).is_some_and(|(_,n,d,_)|n==N-1 && day-i64::from(d)<=STEP+TERM)
    }
    pub(in super::super) fn cutter_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        let Some(f)=self.organization(owner).and_then(|p|p.firm.as_deref()) else{return};
        let Some(m)=self.funded_site_base(f) else{return};
        if m.organization()!=owner{return;}
        let c=&self.technology_v2.alloy.cutters;
        if let Some(o)=c.signed.get(f).filter(|o|o.hard){
            out.signed(TECH,o.day,&m.name,"硬质刀片一组，待当班备料");
        }
        for l in c.stock.values().chain(c.closed.values()).filter(|l|l.maker==f && l.hard){
            if l.receipts().iter().any(|id|self.ledger.disputed(id)){continue;}
            out.used(TECH,l.day,&m.name,1,"组硬质刀片");
            if let Some(j)=&l.job{out.used(TECH,j.day,&m.name,3,"返修节省换刀工时");}
        }
    }
}
