//! Agency contracts concern a single supplementary paid copy. The original
//! public dispatch, telegraph, ordinary editorials and notices never wait.
use super::*;
use crate::formal_bootstrap::{organization_diplomacy::Conflict,telegraph::{DispatchQuery,Section}};

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mandate {
    government:String, leader:String, enemy:String, issue:i64, offered:i64,
    authorized:Option<i64>, source:String, day:i64, text:String, delay_clause:bool,
}

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Supplement {
    mandate:Mandate,
    held:Option<i64>,
    protest:Option<i64>,
    lift:Option<i64>,
}

impl Supplement {
    pub(super) fn suffix(&self)->String {
        let m=&self.mandate;
        format!(":brief:{}:{}:{}:{}:{}",m.source,m.government,m.leader,m.authorized.unwrap_or(-1),m.delay_clause)
    }

    pub(super) fn reference(&self,place:&str)->String {
        let m=&self.mandate;
        format!("{place}|{}|{}|{}|{}|{}",m.enemy,m.day,m.offered,m.source,m.text)
    }

    pub(super) fn credit(&self)->String {
        let m=&self.mandate;
        let status=if self.protest.is_some() {" · 编辑抗议已解限"}
            else if self.lift.is_some() {" · 授权已失效"}
            else if self.held.is_some() {" · 政府曾申请缓发"} else {""};
        format!(" · {} 通稿 {} 第{}日 · {}{status}",m.government,m.source,m.day,m.text)
    }
}

impl Wire {
    // The station charges for the actual circuit only. At most one further
    // circuit of waiting, capped at a day and always before the print deadline.
    pub(super) fn release(&self)->i64 {
        let Some(s)=self.brief.as_ref().filter(|s|s.held.is_some()) else {return self.arrives};
        let until=self.arrives.saturating_add((self.arrives-self.sent).min(MINUTES_PER_DAY)).min(self.edition-1);
        until.min(s.protest.or(s.lift).unwrap_or(until)).max(self.arrives)
    }
}

impl InitialWorld {
    fn brief_jurisdiction(&self,p:&Publication)->Option<&str> {
        let district=*self.administrative_opening.places.get(&p.place)?;
        self.administrative_state.get(district)?.controlling_government_org_id.as_deref()
    }

    fn brief_live(&self,p:&Publication,m:&Mandate)->bool {
        self.brief_jurisdiction(p)==Some(m.government.as_str())
            && self.government_signatory(&m.government,&m.leader)
            && self.bilateral_relation(&m.government,&m.enemy).is_some_and(|r|r.conflict==Conflict::War
                && r.conflict_changed_day.is_none_or(|d|d<=m.day))
    }

    fn brief_offer(&self,p:&Publication)->Option<Mandate> {
        let government=self.brief_jurisdiction(p)?;
        let leader=self.org_registry.office_person(self.org_registry.reporting_row(government)?.id())?;
        let issue=self.newspaper_sale(p)?;
        if self.character_actions.news.get(&p.action_id)?.advertised!=Some(issue)
            || !self.government_signatory(government,leader) {return None;}
        let now=self.clock.snapshot().total_minutes;
        if now<issue || now-issue>=ISSUE_INTERVAL {return None;}
        let day=now/MINUTES_PER_DAY;
        self.player_telegraph(DispatchQuery{section:Some(Section::Military),from_day:Some(day-6),
            through_day:Some(day),..Default::default()}).find_map(|r|{
            r.source_id.strip_prefix("battle:")?.parse::<u64>().ok()?;
            let sides=r.organizations.get(..2)?;
            let enemy=if sides[0]==government {&sides[1]} else if sides[1]==government {&sides[0]} else {return None};
            let m=Mandate{government:government.into(),enemy:enemy.clone(),leader:leader.into(),issue,
                day:r.day,source:r.source_id.clone(),text:format!("{} · {}",r.title,r.summary),
                offered:now,authorized:None,delay_clause:self.technology_known_by(government,"wartime_press_censorship",day-1)};
            self.brief_live(p,&m).then_some(m)
        })
    }

    // Only sign a fresh supplement against the exact public report. Once
    // bought, its original wording is carried by the paid writer's receipt
    // even when the public newspaper has rotated past this report.
    fn brief_source(&self,m:&Mandate)->bool {
        self.player_telegraph(DispatchQuery{section:Some(Section::Military),from_day:Some(m.day),
            through_day:Some(m.day),..Default::default()}).any(|r|r.source_id==m.source
                && r.organizations.get(..2).is_some_and(|sides|sides.contains(&m.government) && sides.contains(&m.enemy))
                && format!("{} · {}",r.title,r.summary)==m.text)
    }

    fn brief_market(&self,p:&Publication,m:&Mandate)->bool {
        self.brief_live(p,m) && self.brief_source(m) && self.newspaper_sale(p)==Some(m.issue)
            && self.character_actions.news.get(&p.action_id).is_some_and(|d|d.advertised==Some(m.issue))
            && self.publications().any(|q|self.brief_jurisdiction(q)==Some(m.government.as_str())
                && (self.news_quote(p,q,false).is_some()
                    || self.newspaper_sale(q).is_some() && self.news_route(p,q).is_some()
                        && self.character_actions.news.get(&q.action_id).is_some_and(|d|d.orders.iter().any(|w|
                            w.source==p.action_id && w.issue==m.issue && w.tickets(q.action_id).iter().all(|t|!self.ledger.disputed(t))))))
    }

    pub(in crate::formal_bootstrap) fn government_press_site(&self,id:&str)->bool {
        self.org_registry.reporting_row(id).and_then(|r|self.org_registry.office_person(r.id()))
            .is_some_and(|leader|self.government_signatory(id,leader))
            && self.political_organization(id).is_some()
            && self.character_actions.news.iter().any(|(&k,d)|{
                let Some(q)=self.character_actions.publications.get(&k) else{return false};
                if d.mandate.as_ref().is_some_and(|m|m.government==id && self.brief_market(q,m)){return true;}
                // Only an already published public syndication within the jurisdiction.
                self.brief_jurisdiction(q)==Some(id) && self.news_editor(q) && d.orders.iter().any(|w|{
                    let Some(p)=self.character_actions.publications.get(&w.source) else{return false};
                    p.organization!=q.organization && p.place!=q.place && self.brief_jurisdiction(p)==Some(id)
                        && w.accepted.is_some() && self.printed_public_issue(q,w.edition)
                        && self.printed_public_issue(p,w.issue) && !self.ledger.disputed(&w.original.tickets()[0])
                        && self.news_route(p,q).is_some() && !self.ledger.disputed(&w.key(k))
                        && self.paid_study_sample(id,w.sent,w.tickets(k))
                })
            })
    }

    pub(super) fn brief_quote(&self,p:&Publication,q:&Publication,issue:i64)->Option<Supplement> {
        let m=self.character_actions.news.get(&p.action_id)?.mandate.as_ref()?;
        m.authorized?;
        (m.issue==issue && self.brief_live(p,m) && self.brief_source(m) && self.brief_jurisdiction(q)==Some(m.government.as_str())
            && !self.character_actions.news.get(&q.action_id).is_some_and(|d|d.orders.iter()
                .any(|w|w.brief.as_ref().is_some_and(|b|b.mandate.source==m.source))))
            .then(||Supplement{mandate:m.clone(),held:None,protest:None,lift:None})
    }

    fn approve_brief_if_delegated(&self,m:&mut Mandate) {
        if m.leader!=self.player && !self.player_directs(&m.government)
            && self.technology_known_by(&m.government,"news_agencies",self.clock.current_day()-1)
            && !self.license_research_stopped(&m.government) {m.authorized=Some(m.offered);}
    }

    pub(super) fn offer_from_desk(&mut self,id:u64) {
        let Some(p)=self.character_actions.publications.get(&id) else {return};
        if p.editor==self.player || self.player_directs(&p.organization)
            || self.license_research_stopped(&p.organization) || self.civic_leader(&p.organization)!=Some(p.editor.as_str()) {return;}
        let Some(mut m)=self.brief_offer(p) else {return};
        if !self.brief_market(p,&m) {return;}
        self.approve_brief_if_delegated(&mut m);
        self.character_actions.news.entry(id).or_default().mandate=Some(m);
    }
}
enum Decision {Offer(u64,Option<Mandate>), Hold(u64,usize), Appeal(u64,usize)}

impl InitialWorld {
    fn brief_actions(&self,id:&str)->Vec<(String,String,Decision)> {
        let now=self.clock.snapshot().total_minutes;
        let mut v=Vec::new();
        for (&k,d) in &self.character_actions.news {
            let Some(p)=self.character_actions.publications.get(&k) else {continue};
            let editor=p.organization==id && p.editor==self.player && self.news_editor(p);
            if editor && d.advertised.is_some() {
                if let Some(m)=&d.mandate {
                    v.push((format!("press:off:{k}:{}",m.offered),format!("撤回代理 {} · 已售照旧",m.source),Decision::Offer(k,None)));
                } else if let Some(m)=self.brief_offer(p).filter(|m|self.brief_market(p,m)) {
                    v.push((format!("press:offer:{k}:{}:{}:{}:{}",m.source,m.leader,m.offered,m.delay_clause),
                        format!("自愿附售本国战报 {} · {} · {} · 不动原刊",m.source,m.text,
                            if m.delay_clause {"允许在途缓发一次，可抗议解限"} else {"不含缓发权"}),Decision::Offer(k,Some(m))));
                }
            }
            if let Some(m)=d.mandate.as_ref().filter(|m|m.government==id && m.leader==self.player
                && self.brief_market(p,m) && self.technology_known_by(id,"news_agencies",self.clock.current_day()-1)) {
                let mut next=m.clone();
                let label=if m.authorized.is_some() {"撤销后续委托"} else {"委托异地分发"};
                next.authorized=m.authorized.is_none().then_some(now);
                v.push((format!("press:sign:{k}:{}:{}:{}",m.source,m.offered,m.authorized.is_some()),
                    format!("{label} · {} #{} · {} · {}",p.organization,k,m.text,if m.delay_clause {"含单份缓发条款"} else {"依时送达"}),
                    Decision::Offer(k,next.authorized.map(|_|next.clone()))));
            }
            for (i,w) in d.orders.iter().enumerate() {
                let Some(s)=&w.brief else {continue};
                let m=&s.mandate;
                if s.held.is_some() && s.protest.is_none() && s.lift.is_none() && w.release()>now &&
                    (editor || self.character_actions.publications.get(&w.source).is_some_and(|from|
                        from.organization==id && from.editor==self.player && self.news_editor(from))) {
                    v.push((format!("press:appeal:{}",w.key(k)),format!("抗议 {} · 即刻解除本份缓发，原传输时间不变",m.source),Decision::Appeal(k,i)));
                }
                if m.government==id && m.leader==self.player && s.held.is_none() && m.delay_clause && now<w.arrives
                    && self.brief_live(p,m) && self.character_actions.publications.get(&w.source).is_some_and(|from|
                        self.brief_live(from,m) && self.news_editor(from))
                    && w.arrives+1<w.edition && w.tickets(k).iter().all(|t|!self.ledger.disputed(t)) {
                    let minutes=(w.arrives-w.sent).min(MINUTES_PER_DAY).min(w.edition-1-w.arrives);
                    v.push((format!("press:hold:{}",w.key(k)),format!("依约要求 {} 至 {} 缓发 {} 分 · 延误降低本期读报参与，报社可抗议",
                        m.source,p.organization,minutes),Decision::Hold(k,i)));
                }
            }
        }
        v
    }

    pub(super) fn brief_choices(&self,id:&str)->impl Iterator<Item=(String,String)> {
        self.brief_actions(id).into_iter().map(|(key,label,_)|(key,label))
    }

    pub(super) fn sign_brief(&mut self,id:&str,key:&str)->io::Result<()> {
        let (_,_,act)=self.brief_actions(id).into_iter().find(|r|r.0==key).ok_or_else(||invalid("战报授权或线路已变化"))?;
        let now=self.clock.snapshot().total_minutes;
        let mut act=act;
        if let Decision::Offer(_,Some(m))=&mut act {self.approve_brief_if_delegated(m);}
        let desk=&mut self.character_actions.news;
        match act {
            Decision::Offer(k,m)=>desk.get_mut(&k).unwrap().mandate=m,
            Decision::Hold(k,i)=>desk.get_mut(&k).unwrap().orders[i].brief.as_mut().unwrap().held=Some(now),
            Decision::Appeal(k,i)=>desk.get_mut(&k).unwrap().orders[i].brief.as_mut().unwrap().protest=Some(now),
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap::character_actions) fn late_brief(&self,r:&Reading)->bool {
        self.character_actions.news.get(&r.publication).is_some_and(|d|d.orders.iter().any(|w|
            w.edition==r.minute && w.accepted.is_some() && w.release()>w.arrives
                && w.tickets(r.publication).iter().all(|id|!self.ledger.disputed(id))))
    }

    pub(super) fn valid_brief(&self,m:&Mandate,now:i64)->bool {
        m.day>=0 && m.day<=m.offered/MINUTES_PER_DAY && m.offered/MINUTES_PER_DAY-m.day<7
            && m.issue>=0 && m.offered>=m.issue && m.offered-m.issue<ISSUE_INTERVAL && m.offered<=now
            && m.government!=m.enemy && !m.leader.is_empty() && !m.text.is_empty() && m.text.len()<4096
            && m.source.strip_prefix("battle:").is_some_and(|n|n.parse::<u64>().is_ok_and(|n|n>0 && (self.historic_battle_id(n) || self.land_battle_record().is_some_and(|b|b.id==n))))
            && (!m.delay_clause || self.held_before_retirement(&m.government,"wartime_press_censorship",m.offered/MINUTES_PER_DAY-1))
            && m.authorized.is_none_or(|a|a>=m.offered && a<=now
                && self.held_before_retirement(&m.government,"news_agencies",a/MINUTES_PER_DAY-1))
    }

    pub(super) fn valid_wire_brief(&self,w:&Wire,q:&Publication,p:&Publication,now:i64)->bool {
        w.brief.as_ref().is_none_or(|s|s.mandate.issue==w.issue && self.valid_brief(&s.mandate,w.sent)
            && s.mandate.authorized.is_some()
            && self.ledger.personal_receipts(&q.editor).any(|r|!r.incoming && r.id==w.tickets(q.action_id)[0].as_str()
                && r.kind=="service_fee" && r.reference==s.reference(&p.place))
            && s.held.is_none_or(|at|s.mandate.delay_clause && at>=w.sent && at<w.arrives && at<=now)
            && s.lift.is_none_or(|at|s.protest.is_none() && s.held.is_some_and(|h|h<=at) && at<w.edition && at<=now)
            && s.protest.is_none_or(|at|s.held.is_some_and(|h|h<=at) && at<w.edition && at<=now)
            && w.accepted.is_none_or(|a|a>=w.release()))
    }
}

impl InitialWorld {
    pub(super) fn brief_adoption(&self,id:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        if !out.has("news_agencies") && !out.has("wartime_press_censorship") {return;}
        for (&k,d) in &self.character_actions.news {
            let Some(p)=self.character_actions.publications.get(&k) else {continue};
            if let Some(m)=d.mandate.as_ref().filter(|m|m.government==id) {
                if let Some(at)=m.authorized {
                    out.signed("news_agencies",at/MINUTES_PER_DAY,self.place_name(&p.place),format!("委托代理 {}",m.source));
                }
            }
            for w in &d.orders {
                let Some(s)=w.brief.as_ref().filter(|s|s.mandate.government==id) else {continue};
                if w.tickets(k).iter().chain(w.original.tickets().iter()).any(|t|self.ledger.disputed(t)) {continue;}
                out.used("news_agencies",w.sent/MINUTES_PER_DAY,self.place_name(&p.place),1,"份代理电稿实售");
                let Some(at)=s.held else {continue};
                let detail=if s.protest.is_some() {"报社已抗议解限"} else if s.lift.is_some() {"授权已失效"} else {"限单份在途电稿"};
                out.signed("wartime_press_censorship",at/MINUTES_PER_DAY,self.place_name(&p.place),detail);
                let minutes=w.release().min(self.clock.snapshot().total_minutes)-w.arrives;
                if minutes>0 {out.used("wartime_press_censorship",at/MINUTES_PER_DAY,self.place_name(&p.place),minutes,"分钟实际延误");}
            }
        }
    }

    // A change of government, armistice, or loss of jurisdiction ends
    // outstanding restrictions. No copy already released can be held again.
    pub(in crate::formal_bootstrap) fn end_brief_holds(&mut self,now:i64) {
        let mut lift=Vec::new();
        for (&k,d) in &self.character_actions.news {
            for (i,w) in d.orders.iter().enumerate() {
                let Some(s)=w.brief.as_ref().filter(|s|s.held.is_some() && s.protest.is_none() && s.lift.is_none()) else {continue};
                if w.release()<=now {continue;}
                if [k,w.source].iter().any(|source|
                    self.character_actions.publications.get(source).is_none_or(|p|!self.brief_live(p,&s.mandate))) {
                    lift.push((k,i,false));
                    continue;
                }
                // One circuit is the time a desk normally has to obtain a
                // confirmation. An autonomous editor protests if the delay
                // consumes this last window before the typesetting deadline.
                let q=&self.character_actions.publications[&k];
                if w.edition-w.release()<=(w.arrives-w.sent) && q.editor!=self.player
                    && !self.player_directs(&q.organization) && !self.license_research_stopped(&q.organization)
                    && self.civic_leader(&q.organization)==Some(q.editor.as_str()) && self.news_editor(q) {
                    lift.push((k,i,true));
                }
            }
        }
        for (k,i,appeal) in lift {
            let s=self.character_actions.news.get_mut(&k).unwrap().orders[i].brief.as_mut().unwrap();
            if appeal {s.protest=Some(now);} else {s.lift=Some(now);}
        }
    }
}

impl Wire {
    pub(super) fn brief_receipt(&self,to:u64)->String {
        let Some(s)=&self.brief else {return String::new()};
        let status=if s.protest.is_some() {"报社抗议解限"} else if s.lift.is_some() {"授权失效解限"}
            else if s.held.is_some() {"依约缓发"} else {"按时传输"};
        format!(" · 政府通稿 {} · {} · 实付稿酬 {} 电费 {} · {} · 收报联 #{} 第{}分",
            s.mandate.government,s.mandate.source,FEE,self.toll(),status,to,self.sent)
    }

    pub(super) fn brief_terms(&self)->String {
        self.brief.as_ref().map_or(String::new(),|s|format!(" · 附 {} 单份通稿 {} · {}",
            s.mandate.government,s.mandate.source,if s.mandate.delay_clause {
                "同意在途缓发一次，最多一个传输时段且不超过一天，可抗议解限"
            } else {"无缓发条款"}))
    }
}

impl InitialWorld {
    pub(super) fn valid_mandate(&self,d:&Desk,now:i64)->bool {
        d.mandate.as_ref().is_none_or(|m|d.advertised==Some(m.issue) && self.valid_brief(m,now))
    }
}
