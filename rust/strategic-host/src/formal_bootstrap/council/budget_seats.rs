//! Only the government's share in a future budget hearing is delegated.
use super::*;
use crate::administrative::AdminId;
const PR:&str="proportional_representation";
const DISTRICT:&str="delegate_mandates";

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Poll {
    pub(super) motion:u64,
    closes:i64,
    lists:BTreeSet<usize>,
    roll:BTreeMap<String,AdminId>,
    // Absence and a signed abstention have different quorum effects.
    ballots:BTreeMap<String,Option<usize>>,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Term {
    pub(super) motion:u64,
    first:i64,
    proportional:bool,
    counts:BTreeMap<AdminId,[u32;4]>,
    attendance:Tally,
    #[serde(default,skip_serializing_if="Option::is_none")]
    compact:Option<crate::formal_bootstrap::regime::governance::JointMinistry>,
}

fn allocate(counts:&BTreeMap<AdminId,[u32;4]>)->Option<([u32;4],Option<[u32;4]>)>{
    let mut local=[0u32;4];
    let mut votes=[0u64;4];
    for district in counts.values(){
        for (sum,v) in votes.iter_mut().zip(district){*sum+=u64::from(*v);}
        let top=*district.iter().max()?;
        if top>0 && district.iter().filter(|&&n|n==top).count()==1{
            local[district.iter().position(|&n|n==top)?]+=1;
        }
    }
    let seats=u64::from(local.iter().sum::<u32>());
    if seats<2{return None;}
    let total=votes.iter().sum::<u64>();
    let mut proportional=votes.map(|v|(v*seats/total) as u32);
    let left=seats as usize-proportional.iter().sum::<u32>() as usize;
    let mut remainders:Vec<_>=votes.iter().enumerate().map(|(i,v)|(v*seats%total,i)).collect();
    remainders.sort_unstable_by(|a,b|b.cmp(a));
    // Equal claims on the last seat cannot be settled by vector order.
    if left>0 && remainders[left-1].0==remainders[left].0{return Some((local,None));}
    for &(_,i) in &remainders[..left]{proportional[i]+=1;}
    Some((local,Some(proportional)))
}

impl InitialWorld {
    fn budget_lists(&self,id:&OrgId)->BTreeSet<usize>{
        if !self.budget_resident_franchise(id.as_str()) || self.elected_revenue(id)!=Some(true){return BTreeSet::new();}
        self.constituency(id,Power::Members).into_iter().filter_map(|(p,n)|match p{
            Principal::Faction(i) if n>0 && i<4=>Some(i),_=>None
        }).collect()
    }

    fn poll_district(&self,id:&OrgId,p:&str)->Option<(AdminId,bool)>{
        let d=self.home_district(p)?;
        let row=self.administration().get(d)?;
        if row.contested || row.controlling_government_org_id.as_deref()!=Some(id.as_str()){return None;}
        Some((d,self.budget_resident(id.as_str(),p)?))
    }

    pub(in crate::formal_bootstrap) fn budget_seat_site(&self,owner:&str)->bool{
        let Ok(id)=OrgId::new(owner) else{return false};
        if self.budget_lists(&id).len()<2{return false;}
        let mut first=None;
        for p in self.named_people(){
            let Some((d,officer))=self.poll_district(&id,p) else{continue};
            if p!=self.player.as_str() && !officer && self.work.contract(&self.work_opening,p).is_none() && self.participation(&id,p).support.is_none(){continue;}
            if first.replace(d).is_some_and(|other|other!=d){return true;}
        }
        false
    }

    pub(super) fn budget_agenda(&self,id:&OrgId)->Vec<Measure>{
        let day=self.clock.current_day();
        let raw=id.as_str();
        if !self.technology_known_by(raw,DISTRICT,day) || self.org_registry.councils.sessions.get(id)
            .is_some_and(|c|c.poll.is_some() || c.term.as_ref().is_some_and(|t|day<t.first+REPRESENTATION_DAYS-REVIEW_DAYS-DRAFT_DAYS))
            || !self.budget_seat_site(raw){return vec![];}
        let mut rows=vec![];
        if self.technology_known_by(raw,PR,day){rows.push(Measure::BudgetSeats(true));}
        rows.push(Measure::BudgetSeats(false));
        rows
    }

    pub(super) fn follow_poll(&mut self,id:&OrgId,n:u64,day:i64,proportional:bool)->io::Result<()>{
        let m=self.motion(id,n)?;
        if day<m.implementation_day(){return Ok(());}
        let existing=self.org_registry.councils.sessions.get(id).and_then(|c|c.poll.as_ref());
        if let Some(p)=existing{
            if p.motion!=n{return self.close_motion(id,n,Stage::Failed,"同届已有选举");}
            if p.closes>day{return Ok(());}
            if p.closes<day{return self.close_motion(id,n,Stage::Failed,"已过本届截票日");}
        }else{
            if !self.budget_agenda(id).contains(&m.measure){return self.close_motion(id,n,Stage::Failed,"改选条件已变");}
            let lists=self.budget_lists(id);
            let roll=self.named_people().filter_map(|p|Some((p.to_owned(),self.poll_district(id,p)?.0))).collect();
            if day!=m.implementation_day(){return self.close_motion(id,n,Stage::Failed,"已错过选民登记日");}
            let c=self.chamber_mut(id);
            c.poll=Some(Poll{motion:n,closes:day+REVIEW_DAYS,lists,roll,ballots:BTreeMap::new()});
            let m=c.motions.iter_mut().find(|m|m.number==n).unwrap();
            m.stage=Stage::Executing;
            m.note=format!("预算代表登记结束，{} 截票",meeting_date(day+REVIEW_DAYS));
            return Ok(());
        }
        let p=existing.unwrap();
        if self.budget_lists(id)!=p.lists{return self.close_motion(id,n,Stage::Failed,"候选派系或选举权已变");}
        let mut counts=BTreeMap::new();
        let mut attendance=Tally::default();
        for (person,&d) in &p.roll{
            let Some((current,officer))=self.poll_district(id,person) else{continue};
            if current!=d{continue;}
            let row=counts.entry(d).or_insert([0u32;4]);
            let choice=if let Some(v)=p.ballots.get(person){
                *v
            }else if person==&self.player{
                attendance.neutral+=1;continue;
            }else{
                // Prefer an actual endorsement. Without one, sitting cabinet
                // members back administration and employed residents their district.
                let part=self.participation(id,person);
                part.joined.or(part.support).or_else(||if officer{Some(1)}
                    else{self.work.contract(&self.work_opening,person).map(|_|0)})
            };
            if let Some(i)=choice.filter(|i|p.lists.contains(i)){
                row[i]+=1;attendance.support+=1;
            }else{attendance.abstain+=1;}
        }
        let Some((local,pr))=allocate(&counts).filter(|(_,pr)|attendance.quorum() && (!proportional || pr.is_some())) else{
            return self.close_motion(id,n,Stage::Failed,"出席不足、同票或有效选区不足两席，维持原制");
        };
        let note=format!("预算代表 · 有效票 {}，弃权 {}，未投 {} · 选区 {:?}，比例 {} · 次日起九十日，仅政府预算议席",
            attendance.support,attendance.abstain,attendance.neutral,local,pr.map_or_else(||"末席同余未决".to_owned(),|s|format!("{s:?}")));
        self.chamber_mut(id).term=Some(Term{motion:n,first:day+1,proportional,counts,attendance,compact:None});
        self.close_motion(id,n,Stage::Completed,&note)
    }


    pub fn budget_ballot_actions(&self)->Vec<(String,String)>{
        let mut out=Vec::new();
        for (id,c) in &self.org_registry.councils.sessions{
            let Some(p)=&c.poll else{continue};
            if self.clock.current_day()>=p.closes || p.ballots.contains_key(&self.player)
                || !p.roll.get(&self.player).is_some_and(|d|self.poll_district(id,&self.player).is_some_and(|(now,_)|now==*d))
                || self.budget_lists(id)!=p.lists{continue;}
            let mode=if self.motion(id,p.motion).is_ok_and(|m|m.measure==Measure::BudgetSeats(true)){"总票比例"}else{"选区胜出"};
            for choice in p.lists.iter().copied().chain([4]){
                let label=if choice==4{"弃权"}else{self.faction_name(id,choice)};
                out.push((format!("{} · 预算代表 · {} · {}前亲投{}，签后不可更改",self.organization_display_name(id.as_str(),false),
                    mode,meeting_date(p.closes),label),format!("{}:{choice}",p.motion)));
            }
        }
        out
    }

    pub fn cast_budget_ballot(&mut self,key:&str)->io::Result<String>{
        if !self.budget_ballot_actions().iter().any(|(_,k)|k==key){return Err(invalid("选民资格、选期或票据已变"));}
        let (n,i)=key.split_once(':').ok_or_else(||invalid("无此选票"))?;
        let n=n.parse::<u64>().map_err(|_|invalid("无此选期"))?;
        let i=i.parse::<usize>().map_err(|_|invalid("无此派系"))?;
        let p=self.org_registry.councils.sessions.values_mut().filter_map(|c|c.poll.as_mut())
            .find(|p|p.motion==n).ok_or_else(||invalid("选期已过"))?;
        p.ballots.insert(self.player.clone(),(i<4).then_some(i));
        Ok("本人选票已封存，仅用于本次预算代表改选".into())
    }

    pub(in crate::formal_bootstrap) fn budget_delegation(&self,id:&OrgId)->Option<[u32;4]>{
        let c=self.org_registry.councils.sessions.get(id)?;
        let t=c.term.as_ref()?;
        let day=self.clock.current_day();
        if day<t.first || day>=t.first+REPRESENTATION_DAYS || !self.budget_resident_franchise(id.as_str())
            || c.motions.iter().any(|m|m.opened<t.first && !m.stage.finished() && matches!(m.measure,Measure::Levy{..})){return None;}
        let (local,pr)=allocate(&t.counts)?;
        if t.proportional{pr}else{Some(local)}
    }

    pub(super) fn valid_budget_elections(&self,id:&OrgId,c:&Chamber,seats:usize,today:i64)->bool{
        if !c.motions.iter().all(|m|match m.measure{
            Measure::BudgetSeats(pr)=>m.basis==Power::Members && self.political_organization(id.as_str()).is_some()
                && self.held_before_retirement(id.as_str(),DISTRICT,m.opened)
                && (!pr || self.held_before_retirement(id.as_str(),PR,m.opened))
                && (!(m.stage.binding() || m.stage==Stage::Completed) || m.tally.carried(true))
                && (m.stage!=Stage::Executing || c.poll.as_ref().is_some_and(|p|p.motion==m.number)),
            _=>true
        }){return false;}
        if let Some(p)=&c.poll{
            if !self.motion(id,p.motion).is_ok_and(|m|m.stage==Stage::Executing && matches!(m.measure,Measure::BudgetSeats(_))
                && p.closes==m.implementation_day()+REVIEW_DAYS && p.closes>today && p.closes<=today+REVIEW_DAYS)
                || p.lists.len()<2 || p.lists.iter().any(|&i|i>=seats || i>=4)
                || p.roll.values().collect::<BTreeSet<_>>().len()<2
                || p.roll.iter().any(|(v,d)|v.is_empty() || self.administration().get(*d).is_none())
                || p.ballots.iter().any(|(v,i)|!p.roll.contains_key(v)||i.is_some_and(|i|!p.lists.contains(&i))){return false;}
        }
        if let Some(t)=&c.term{
            if !self.motion(id,t.motion).is_ok_and(|m|m.stage==Stage::Completed && m.measure==Measure::BudgetSeats(t.proportional)
                && m.closed.and_then(|d|d.checked_add(1))==Some(t.first) && t.first==m.implementation_day()+REVIEW_DAYS+1)
                || t.counts.iter().any(|(d,r)|self.administration().get(*d).is_none() || r.iter().skip(seats).any(|&v|v>0))
                || t.attendance.checked_total().is_none() || !t.attendance.quorum() || t.attendance.veto!=0 || t.attendance.oppose!=0
                || t.counts.values().flatten().map(|&n|u64::from(n)).sum::<u64>()!=t.attendance.support
                || allocate(&t.counts).is_none_or(|(_,pr)|t.proportional && pr.is_none()
                    || t.compact.as_ref().is_some_and(|c|!t.proportional || !c.valid_for(self,id,t.motion,t.first,t.first+REPRESENTATION_DAYS,pr.unwrap_or_default()))){return false;}
        }
        true
    }
}

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn seat_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(PR) && !out.has(DISTRICT) && !out.has("coalition_government"){return;}
        let Ok(id)=OrgId::new(owner) else{return};
        let Some(c)=self.org_registry.councils.sessions.get(&id) else{return};
        if let Some(p)=&c.poll{
            if let Ok(m)=self.motion(&id,p.motion){
                let topic=if m.measure==Measure::BudgetSeats(true){PR}else{DISTRICT};
                out.signed(topic,m.decide,"预算议会",format!("选民登记 {}，{} 截止",p.roll.len(),meeting_date(p.closes)));
            }
        }
        if let Some(t)=&c.term{
            if let Some(c)=&t.compact{c.adoption(self,&id,out);}
            let Some((local,_))=allocate(&t.counts) else{return};
            let n=local.iter().sum::<u32>();
            out.used(DISTRICT,t.first-1,"预算代表改选",n as i64,"席");
            if t.proportional{out.used(PR,t.first-1,"跨区按票分席",n as i64,"席");}
        }
    }
}

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn elected_budget_term(&self,id:&OrgId)
        ->Option<(u64,i64,i64,Option<&crate::formal_bootstrap::regime::governance::JointMinistry>)>{
        let t=self.org_registry.councils.sessions.get(id)?.term.as_ref()?;
        let end=t.first+REPRESENTATION_DAYS;
        (t.proportional && (t.first..end).contains(&self.clock.current_day())
            && self.budget_resident_franchise(id.as_str())).then_some((t.motion,t.first,end,t.compact.as_ref()))
    }

    pub(in crate::formal_bootstrap) fn record_ministry(&mut self,id:&OrgId,c:crate::formal_bootstrap::regime::governance::JointMinistry){
        self.chamber_mut(id).term.as_mut().expect("verified budget term").compact=Some(c);
    }

    pub(in crate::formal_bootstrap) fn common_revenue_plan(&self,id:&OrgId,pair:[usize;2])->Option<(u16,u16)>{
        self.levy_agenda(id).into_iter().find_map(|m|{
            let Measure::Levy{axis:Levy::Domestic,before,after}=m else{return None};
            pair.into_iter().all(|i|self.levy_preference(id,Levy::Domestic,before,after,i==0)>0).then_some((before,after))
        })
    }
}
