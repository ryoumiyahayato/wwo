//! A fiscal platform is a joint nomination, not a second constitutional roll.
use super::*;
use crate::formal_bootstrap::council::{Levy,Measure};
const TOPIC:&str="coalition_government";

#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct Compact{
    term:u64,proposed:i64,cursor:usize,slots:[usize;2],candidate:String,
    before:u16,after:u16,
    // None denotes the caucus's institutional decision. A player mandate
    // always requires a personal signature at the corresponding step.
    authors:[Option<String>;2],
    filed:Option<i64>,left:Option<(usize,i64)>,
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) enum Step{Offer,Accept,Leave}

impl Compact{
    fn programme(&self)->Measure{Measure::Levy{axis:Levy::Domestic,before:self.before,after:self.after}}
    fn change(&self,g:&Government)->GovernmentProposal{
        transfer(PowerTransfer::NoConfidence,g.cabinet_after(self.cursor),&self.candidate)
    }
    fn enacted(&self,g:&Government)->Option<i64>{
        let filed=self.filed?;
        let record=g.records.get(self.cursor)?;
        let GovernmentAction::Ratified{motion,..}=&record.action else{return None};
        (motion.introduced_minute==filed && motion.sponsor==Some(self.slots[0]) && motion.proposal==self.change(g))
            .then_some(record.minute/MINUTES_PER_DAY)
    }
    fn described(&self,w:&InitialWorld,id:&OrgId)->String{
        let name=w.person_profile(&self.candidate).map_or_else(|_|self.candidate.clone(),|p|p.name);
        format!("{} 与 {} · 提名{} · 国内税 {}→{} 基点另议",w.faction_name(id,self.slots[0]),w.faction_name(id,self.slots[1]),name,self.before,self.after)
    }
}

impl InitialWorld{
    fn ministry_offer(&self,id:&OrgId,lead:usize)->Option<Compact>{
        let raw=id.as_str();
        let g=self.regime.governance.0.get(raw)?;
        let day=self.clock.current_day();
        if !g.clauses().permits_transfer(PowerTransfer::NoConfidence) || g.motion.is_some()
            || g.regency.is_some() || g.deferred_succession || self.political_successor(raw).is_some(){return None;}
        let (term,_,end,_)=self.elected_budget_term(id)?;
        if day+10>=end{return None;}
        let seats=self.budget_delegation(id)?;
        let total=seats.iter().sum::<u32>();
        let first=*seats.get(lead)?;
        if first==0 || first*2>total{return None;}
        let partner=(0..4).find(|&i|i!=lead && seats[i]*2<=total && (seats[i]+first)*2>total)?;
        let slots=[lead,partner];
        let candidate=g.cabinet().ministers.iter().map(String::as_str).chain(slots.into_iter().filter_map(|i|self.faction_chair(id,i)))
            .find(|&p|{
                let proposal=transfer(PowerTransfer::NoConfidence,g.cabinet(),p);
                p!=self.player.as_str() && self.cabinet_age_qualified(raw,p)
                    && self.check_government_proposal(raw,g,&proposal).is_ok()
                    && slots.iter().all(|&i|self.caucus_accepts(id,i,&proposal))
                    && !self.government_electorate(raw,g.cabinet(),g.clauses(),&proposal).is_empty()
            })?;
        let (before,after)=self.common_revenue_plan(id,slots)?;
        Some(Compact{term,proposed:day,cursor:g.records.len(),slots,candidate:candidate.into(),before,after,
            authors:[None,None],filed:None,left:None})
    }

    pub(in crate::formal_bootstrap) fn coalition_site(&self,raw:&str)->bool{
        let Ok(id)=OrgId::new(raw) else{return false};
        if self.elected_budget_term(&id).is_none(){return false;}
        if (0..4).any(|i|self.ministry_offer(&id,i).is_some()){return true;}
        // A paid budget round and a current split chamber permit drafting.
        // Candidate consent, transfer, timing and the actual programme stay in ministry_offer.
        let Some(g)=self.regime.governance.0.get(raw) else{return false};
        if !g.clauses().permits_transfer(PowerTransfer::NoConfidence)
            || !self.executive_budget_site(raw){return false;}
        let Some(seats)=self.budget_delegation(&id) else{return false};
        let n=seats.iter().sum::<u32>();
        let viable=|i:usize|seats[i]>0 && seats[i]*2<=n && self.faction_chair(&id,i).is_some();
        (0..4).any(|i|viable(i) && (i+1..4).any(|j|viable(j) && (seats[i]+seats[j])*2>n))
    }

    fn confirm_joint_offer(&self,id:&OrgId,c:&Compact)->bool{
        c.left.is_none() && c.filed.is_none() && (1..=6).contains(&(self.clock.current_day()-c.proposed))
            && c.authors[0].as_ref().map_or_else(||!self.represents_faction(id,c.slots[0],&self.player),
                |p|self.represents_faction(id,c.slots[0],p))
            && self.ministry_offer(id,c.slots[0]).is_some_and(|mut fresh|{
                fresh.proposed=c.proposed;fresh.authors=c.authors.clone();fresh==*c
            })
    }

    pub(super) fn joint_options(&self,id:&OrgId)->Vec<ConstitutionCommand>{
        let Some((_,_,_,existing))=self.elected_budget_term(id) else{return vec![]};
        if !self.technology_known_by(id.as_str(),TOPIC,self.clock.current_day()){return vec![];}
        let mut result=Vec::new();
        let mut add=|slot,step:Step,c:&Compact,title:&str|result.push(ConstitutionCommand{
            caption:format!("{title} · {}",c.described(self,id)),action:Action::Joint(slot,step,c.clone())});
        for i in 0..4{
            if !self.represents_faction(id,i,&self.player){continue;}
            if let Some(c)=existing{
                if !c.slots.contains(&i) || c.left.is_some(){continue;}
                if c.slots[1]==i && self.confirm_joint_offer(id,c) && c.authors[0].as_ref()!=Some(&self.player){
                    add(i,Step::Accept,c,"同意联名送审，仍须宪制表决");
                }
                add(i,Step::Leave,c,"拒绝或退出纲领，已送议案照旧");
            }else if let Some(c)=self.ministry_offer(id,i){add(i,Step::Offer,&c,"发起联合组阁，等对方确认");}
        }
        result
    }

    pub(super) fn sign_joint(&mut self,id:&OrgId,i:usize,step:Step,mut c:Compact,actor:Option<String>)->io::Result<()>{
        match step{
            Step::Offer=>c.authors[0]=actor,
            Step::Leave=>c.left=Some((i,self.clock.current_day())),
            Step::Accept=>{
                if !self.confirm_joint_offer(id,&c){return Err(invalid("联名授权或议程已变"));}
                let proposal=c.change(&self.regime.governance.0[id.as_str()]);
                self.file_constitution(id,c.slots[0],id.as_str(),None,proposal)?;
                c.filed=Some(self.clock.snapshot().total_minutes);
                c.authors[1]=actor;
            }
        }
        self.record_ministry(id,c);
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn consider_ministry(&mut self,id:&OrgId)->io::Result<()>{
        let Some((_,_,_,prior))=self.elected_budget_term(id) else{return Ok(())};
        let day=self.clock.current_day();
        if !self.technology_known_by(id.as_str(),TOPIC,day) || self.political_successor(id.as_str()).is_some(){return Ok(());}
        let free=|i|!self.represents_faction(id,i,&self.player);
        if let Some(c)=prior.cloned(){
            if c.left.is_some() || !free(c.slots[1]) || c.proposed>=day
                || self.player_directs(id.as_str()) && c.authors[0].is_none(){return Ok(());}
            if c.filed.is_none() && self.confirm_joint_offer(id,&c){
                self.sign_joint(id,c.slots[1],Step::Accept,c,None)?;
            }else if c.filed.is_some() && self.joint_advice(id).is_some() && self.common_revenue_plan(id,c.slots)!=Some((c.before,c.after)){
                self.sign_joint(id,c.slots[1],Step::Leave,c,None)?;
            }
        }else if day%7==0 && !self.player_directs(id.as_str()){
            if let Some(c)=(0..4).filter(|&i|free(i)).find_map(|i|self.ministry_offer(id,i)){
                self.sign_joint(id,c.slots[0],Step::Offer,c,None)?;
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn joint_advice(&self,id:&OrgId)->Option<([usize;2],Measure,i64)>{
        let c=self.elected_budget_term(id)?.3?;
        let g=self.regime_government(id.as_str())?;
        let day=c.enacted(g)?;
        if c.left.is_some() || self.clock.current_day()<=day || g.records.len()!=c.cursor+1
            || !g.clauses().permits_transfer(PowerTransfer::NoConfidence)
            || self.statutory_rates(id.as_str())?.domestic_bp!=c.before{return None;}
        Some((c.slots,c.programme(),day))
    }

    pub(super) fn describe_joint(&self,id:&OrgId,g:&Government)->Option<String>{
        let c=self.elected_budget_term(id)?.3?;
        let status=if c.left.is_some(){"已退出"}else if self.joint_advice(id).is_some(){"已交接，后续税案协商"}
            else if c.enacted(g).is_some(){"已交接，纲领未生效或已届满"}
            else if let Some(at)=c.filed{
                if g.motion.as_ref().is_some_and(|m|m.introduced_minute==at){"待法定交接"}else{"未获交接"}
            }else if self.clock.current_day()-c.proposed>6{"邀约失效"}else{"待另一派确认，六日内有效"};
        Some(format!("联合组阁 · {status} · {}",c.described(self,id)))
    }
}

impl Compact{
    pub(in crate::formal_bootstrap) fn valid_for(&self,w:&InitialWorld,id:&OrgId,term:u64,first:i64,last:i64,seats:[u32;4])->bool{
        let Some(g)=w.regime_government(id.as_str()) else{return false};
        let now=w.clock.current_day();
        let [i,j]=self.slots;
        let n=seats.iter().sum::<u32>();
        if self.term!=term || self.cursor>g.records.len() || i>=4 || j>=4 || i==j
            || seats[i]*2>n || seats[j]*2>n || (seats[i]+seats[j])*2<=n
            || self.proposed<first || self.proposed>now || self.proposed+10>=last
            || !w.held_before_retirement(id.as_str(),TOPIC,self.proposed)
            || !g.clauses_after(self.cursor).permits_transfer(PowerTransfer::NoConfidence)
            || !self.candidate.starts_with("person:") || g.cabinet_after(self.cursor).leader.as_ref()==Some(&self.candidate) || self.before>10_000 || self.after>10_000
            || !(1..=10).contains(&self.before.abs_diff(self.after))
            || self.authors.iter().flatten().any(|p|!p.starts_with("person:"))
            || self.authors[0].is_some() && self.authors[0]==self.authors[1]
            || self.filed.is_none() && self.authors[1].is_some()
            || self.filed.is_some_and(|m|!(1..=6).contains(&(m/MINUTES_PER_DAY-self.proposed)) || m>w.clock.snapshot().total_minutes)
            || self.left.is_some_and(|(slot,day)|!self.slots.contains(&slot) || day>now || day>=last
                || day<self.filed.map_or(self.proposed,|m|m/MINUTES_PER_DAY)){return false;}
        true
    }

    pub(in crate::formal_bootstrap) fn adoption(&self,w:&InitialWorld,id:&OrgId,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        let Some(g)=w.regime_government(id.as_str()) else{return};
        if let Some(d)=self.enacted(g){
            out.used(TOPIC,d,"经宪制表决交接",1,"届");
        }else if let Some(m)=self.filed{
            out.signed(TOPIC,m/MINUTES_PER_DAY,"两派联名","已送宪制程序，未交接");
        }
    }
}
