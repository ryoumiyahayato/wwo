//! One original article per paid issue. A wire license buys no paper, vote
//! or reach. The recipient still needs its own local issue and subscriptions.
#[path="bulletin.rs"]
mod bulletin;
use super::*;
use crate::formal_ledger::{Ledger,PaymentLeg};

// Same correspondent honorarium and station tariff as foreign filings.
const FEE:i64=100;

#[derive(Default,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap::character_actions) struct Desk {
    advertised:Option<i64>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    mandate:Option<bulletin::Mandate>,
    orders:Vec<Wire>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    memoir:Option<Memoir>,
}

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    source:u64, issue:i64, sent:i64, arrives:i64, edition:i64,
    station:String, accepted:Option<i64>,
    subscriber:String, original:Reading,
    #[serde(default,skip_serializing_if="Option::is_none")]
    brief:Option<bulletin::Supplement>,
}

impl Wire {
    fn key(&self,to:u64)->String {
        format!("news:{to}:{}:{}:{}:{}:{}:{}",self.edition,self.source,self.issue,self.sent,self.arrives,self.original.offset)+&self.brief.as_ref().map(|s|s.suffix()).unwrap_or_default()
    }
    fn tickets(&self,to:u64)->[String;2] {
        let key=self.key(to);
        [format!("{key}:writer"),format!("{key}:station")]
    }
    fn toll(&self)->i64 {1+(self.arrives-self.sent)/60}
}

impl InitialWorld {
    pub(super) fn news_editor(&self,p:&Publication)->bool {
        !p.closed && !p.underground && self.current_place(&p.editor)==Some(p.place.as_str())
            && self.organization(&p.organization).is_some_and(|o|o.place==p.place)
            && self.organization_operating(&p.organization)
            && self.civic_legality(&p.organization)==Some(CivicLegality::Legal)
            && self.require_coordinator(&p.organization,&p.editor).is_ok()
            && self.character_is_member(&p.organization,&p.editor)
            && !self.character_action_busy(&p.editor)
            && self.character.system.language(&p.editor).is_some_and(|l|self.character.system.can_read(&p.editor,l))
    }

    fn newspaper_sale(&self,p:&Publication)->Option<i64> {
        let minute=p.issues.last()?.minute;
        (self.news_editor(p) && self.character_actions.readings.keys().any(|id|
            self.current_reading(id).is_some_and(|(r,_)|r.publication==p.action_id && r.minute==minute
                && self.local_readers(id,p)>0))).then_some(minute)
    }

    pub(super) fn original_issue(&self,to:u64,minute:i64)->bool {
        !self.character_actions.news.get(&to).is_some_and(|d|
            d.orders.iter().any(|w|w.edition==minute && w.accepted.is_some()))
    }

    fn news_route(&self,p:&Publication,q:&Publication)->Option<(i64,i64)> {
        self.active_wire_window((self.market_unit_at(&q.place)?,self.place_coordinates(&q.place)?),
            (self.market_unit_at(&p.place)?,self.place_coordinates(&p.place)?))
    }

    pub(super) fn pending_memoir(&self,id:u64,edition:i64)->Option<Memoir> {
        self.character_actions.news.get(&id)?.memoir.filter(|m|m.edition==edition)
    }

    fn news_quote(&self,p:&Publication,q:&Publication,advertised:bool)->Option<Wire> {
        if p.organization==q.organization || p.editor==q.editor
            || !self.character.system.can_read(&q.editor,self.character.system.language(&p.editor)?) {return None;}
        let issue=self.newspaper_sale(p)?;
        if !self.original_issue(p.action_id,issue) {return None;}
        let (subscriber,original)=self.character_actions.readings.iter().find(|(_,r)|
            r.publication==p.action_id && r.minute==issue && r.pool.is_some()
                && !self.ledger.disputed(&r.tickets()[0]))?;
        let sent=self.clock.snapshot().total_minutes;
        if advertised && (self.character_actions.news.get(&p.action_id)?.advertised!=Some(issue)
            || self.license_research_stopped(&p.organization) && p.editor!=self.player
            || !self.technology_known_by(&p.organization,"news_agencies",issue/MINUTES_PER_DAY-1)) {return None;}
        self.newspaper_sale(q)?;
        let edition=q.next_issue_minute;
        if self.pending_memoir(q.action_id,edition).is_some() || self.character_actions.news.get(&q.action_id).is_some_and(|d|d.orders.iter()
            .any(|w|w.edition==edition || w.source==p.action_id && w.issue==issue)) {return None;}
        let arrives=sent.checked_add(self.news_route(p,q)?.0)?;
        if arrives<=sent || arrives>=edition {return None;}
        let station=self.macro_economy.markets().get(self.market_unit_at(&p.place)?)?.id.clone();
        let w=Wire{source:p.action_id,issue,sent,arrives,edition,station,accepted:None,
            subscriber:subscriber.clone(),original:original.clone(),
            brief:if advertised {self.brief_quote(p,q,issue)} else {None}};
        let a=self.ledger.default_account(&q.editor)?;
        let b=self.ledger.default_account(&p.editor)?;
        let c=self.ledger.default_account(&w.station)?;
        let unit=self.market_unit_at(&q.place)?;
        // A prospective agency sees a paid foreign paper, not its
        // editor's wallet. The buyer alone checks spendable cash.
        if a.denomination!=b.denomination || a.denomination!=c.denomination
            || c.account_id!=Ledger::market_account_id(&w.station) {return None;}
        if !advertised {return Some(w);}
        let paper=self.retail_quote_at(unit,&self.stock_center(unit,&q.place),"paper",q.paper_milli).ok()?;
        (a.available.saturating_sub(paper.amount_centimes)>=(FEE+w.toll())*if q.editor==self.player {1} else {2}
            && self.ledger.room_for_receipt(b.account_id).is_some_and(|room|room>=FEE)
            && self.ledger.room_for_receipt(c.account_id).is_some_and(|room|room>=w.toll())).then_some(w)
    }

    pub(in crate::formal_bootstrap) fn agency_site(&self,id:&str)->bool {
        self.publications().any(|p|p.organization==id && self.newspaper_sale(p).is_some()
            && self.publications().any(|q|self.news_quote(p,q,false).is_some()))
    }

    fn buy_news(&mut self,to:u64,w:Wire)->io::Result<()> {
        let q=&self.character_actions.publications[&to];
        let p=&self.character_actions.publications[&w.source];
        let account=|id:&str|self.ledger.default_account(id).map(|a|a.account_id.to_owned())
            .ok_or_else(||invalid("电稿账户失效"));
        let payer=account(&q.editor)?;
        let writer=account(&p.editor)?;
        let station=account(&w.station)?;
        let [a,b]=w.tickets(to);
        let reference=w.brief.as_ref().map(|b|b.reference(&p.place));
        self.ledger.batch_payment(&w.key(to),&[
            PaymentLeg{id:&a,from:&payer,to:&writer,amount:FEE,kind:"service_fee",reference:reference.as_deref().unwrap_or(&p.place)},
            PaymentLeg{id:&b,from:&payer,to:&station,amount:w.toll(),kind:"service_fee",reference:&p.place}
        ],w.sent,&BTreeMap::new())?;
        let desk=self.character_actions.news.entry(to).or_default();
        desk.orders.retain(|old|w.sent-old.edition<ISSUE_INTERVAL);
        desk.orders.push(w);
        Ok(())
    }

    fn arrived_wire(&self,q:&Publication,w:&Wire)->bool {
        let now=self.clock.snapshot().total_minutes;
        let Some(p)=self.character_actions.publications.get(&w.source) else {return false};
        w.release()<=now && now<=w.edition && self.news_editor(q)
            && self.character.system.language(&p.editor).is_some_and(|l|self.character.system.can_read(&q.editor,l))
            && self.news_route(p,q).is_some_and(|(_,since)|since<=w.sent)
            && self.printed_public_issue(p,w.issue) && !self.ledger.disputed(&w.original.tickets()[0])
            && w.tickets(q.action_id).iter().all(|t|!self.ledger.disputed(t))
    }

    // The same NPC coordinator who personally financed the issue can
    // commission one contrasting editorial. Keep the next paper purchase
    // and at least another full fee free. No society account is touched.
    pub(in crate::formal_bootstrap::character_actions) fn review_wire_news(&mut self,id:u64,now:i64) {
        self.expire_wire_news(self.clock.snapshot().total_minutes);
        let p=&self.character_actions.publications[&id];
        if self.newspaper_sale(p)!=Some(now) {return;}
        if self.original_issue(id,now) && p.editor!=self.player && !self.player_directs(&p.organization)
            && self.civic_leader(&p.organization)==Some(p.editor.as_str()) && !self.license_research_stopped(&p.organization)
            && self.technology_known_by(&p.organization,"news_agencies",now/MINUTES_PER_DAY-1) {
            let desk=self.character_actions.news.entry(id).or_default();
            desk.mandate=None;
            desk.advertised=Some(now);
        }
        if self.character_actions.news.is_empty() {return;}
        self.offer_from_desk(id);
        let mut orders=Vec::new();
        for q in self.publications().filter(|q|!q.closed && !q.underground && q.editor!=self.player
            && !self.player_directs(&q.organization) && self.civic_leader(&q.organization)==Some(q.editor.as_str())
            && !self.license_research_stopped(&q.organization)) {
            if let Some(w)=self.character_actions.news.keys().filter(|&&s|id==q.action_id || id==s)
                .filter_map(|s|self.news_quote(&self.character_actions.publications[s],q,true))
                .filter(|w|w.brief.is_some() || w.original.report.is_some() || self.character_actions.publications[&w.source].ideology!=q.ideology)
                .filter(|w|self.ledger.default_account(&q.editor).is_some_and(|a|a.available/2>=FEE+w.toll()))
                .min_by_key(|w|(w.arrives,w.source)) {
                orders.push((q.action_id,w));
            }
        }
        for (to,w) in orders {
            if let Some(fresh)=self.news_quote(&self.character_actions.publications[&w.source],
                &self.character_actions.publications[&to],true) {let _=self.buy_news(to,fresh);}
        }
    }

    pub(super) fn expire_wire_news(&mut self,now:i64) {
        self.end_brief_holds(now);
        self.character_actions.news.retain(|_,d|{
            if d.advertised.is_some_and(|m|now-m>=ISSUE_INTERVAL) {d.advertised=None;d.mandate=None;}
            d.orders.retain(|w|now-w.edition<ISSUE_INTERVAL);
            if d.memoir.is_some_and(|m|m.edition<now) {d.memoir=None;}
            d.memoir.is_some() || d.advertised.is_some() || !d.orders.is_empty()
        });
    }

    pub(in crate::formal_bootstrap) fn wire_receipts(&self)->impl Iterator<Item=String>+'_ {
        self.character_actions.news.iter().flat_map(|(&to,d)|d.orders.iter().flat_map(move|w|
            w.tickets(to).into_iter().chain([
                w.original.tickets()[0].clone(),
                format!("purchase:character-press:{}:{}",w.source,w.issue),
                format!("purchase:character-press:{to}:{}",w.edition-ISSUE_INTERVAL),
            ])))
    }
    fn signed_editorial(&self,p:&Publication,w:&Wire)->String {
        let minute=w.issue;
        let writer=self.person_profile(&p.editor).map_or_else(|_|p.editor.clone(),|v|v.name);
        let topic=&self.research_foundation().society.topics[topic(p.ideology)];
        let report=if w.original.report.is_some() {" · 本期调查会费与印纸支出"} else {""};
        let memoir=w.original.memoir.map_or(String::new(),|m|format!(" · 署名战地回忆 · {}",m.voice.title()));
        format!("{} · {} · {} · 第 {} 日原刊 #{} · {} · {}{report}{memoir}",self.place_name(&p.place),
            self.organization_display_name(&p.organization,false),writer,minute/MINUTES_PER_DAY,
            p.action_id,topic.name,topic.limit)+&w.brief.as_ref().map(|s|s.credit()).unwrap_or_default()
    }

    pub(super) fn wire_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        self.brief_adoption(owner,out);
        // The selling desk owns the method. Do not identify buyers or
        // infer that buying a wire makes the recipient a news agency.
        for (&to,d) in &self.character_actions.news {
            for w in &d.orders {
                let Some(p)=self.character_actions.publications.get(&w.source).filter(|p|p.organization==owner) else {continue};
                if w.tickets(to).iter().chain(w.original.tickets().iter()).any(|k|self.ledger.disputed(k)) {continue;}
                out.used("news_agencies",w.sent/MINUTES_PER_DAY,self.place_name(&p.place),1,"份署名电稿已售发");
            }
        }
    }

    pub(super) fn wire_byline(&self,p:&Publication,r:&Reading)->String {
        let w=self.character_actions.news[&r.publication].orders.iter()
            .find(|w|w.edition==r.minute && w.source==p.action_id && w.accepted.is_some()).expect("reprinted source");
        format!("署名电稿 · {} · 转载共用原稿源",self.signed_editorial(p,w))
    }

    pub(super) fn reprinted_source(&self,r:&Reading)->Option<&Publication> {
        let w=self.character_actions.news.get(&r.publication)?.orders.iter()
            .find(|w|w.edition==r.minute && w.accepted.is_some())?;
        let source=self.character_actions.publications.get(&w.source)?;
        (self.printed_public_issue(source,w.issue) && !self.ledger.disputed(&w.original.tickets()[0])
            && w.tickets(r.publication).iter().all(|id|!self.ledger.disputed(id))).then_some(source)
    }

    // The decision uses the editor's current language, local presence and
    // office. Lost wire service before confirmation does not refund a sale.
    pub(in crate::formal_bootstrap::character_actions) fn consider_news(&mut self,to:u64,now:i64) {
        let Some(d)=self.character_actions.news.get(&to) else {return};
        let q=&self.character_actions.publications[&to];
        if q.editor==self.player || self.player_directs(&q.organization) || self.license_research_stopped(&q.organization) {return;}
        let Some(i)=d.orders.iter().position(|w|w.edition==now && w.accepted.is_none()
            && self.arrived_wire(q,w) && self.character.system.language(&self.character_actions.publications[&w.source].editor)
                .is_some_and(|l|self.character.system.can_read(&q.editor,l))) else {return};
        self.character_actions.news.get_mut(&to).unwrap().orders[i].accepted=Some(now);
    }

    pub(in crate::formal_bootstrap) fn news_choices(&self,owner:&str)->Vec<(String,String)> {
        let now=self.clock.snapshot().total_minutes;
        let mut rows=self.daily_choices(owner);
        rows.extend(self.microphone_choices(owner));
        rows.extend(self.letter_choices(owner));
        rows.extend(self.poster_choices(owner));
        rows.extend(self.gallery_choice(owner));
        rows.extend(self.insert_choice(owner));
        rows.extend(self.branch_choice(owner));
        rows.extend(self.brief_choices(owner));
        for q in self.publications().filter(|q|q.organization==owner && q.editor==self.player && self.news_editor(q)) {
            let to=q.action_id;
            let desk=self.character_actions.news.get(&to);
            if let Some(m)=self.newspaper_sale(q).filter(|m|
                self.original_issue(to,*m) && self.technology_known_by(owner,"news_agencies",*m/MINUTES_PER_DAY-1)) {
                let listed=desk.is_some_and(|d|d.advertised==Some(m));
                rows.push((format!("list:{to}:{m}:{listed}"),format!("{}本期署名电稿 #{} · 每份稿酬 {}",
                    if listed {"撤回"} else {"公开供应"},to,self.organization_currency(owner).amount(FEE))));
            }
            if let Some(w)=desk.and_then(|d|d.orders.iter().find(|w|w.edition==q.next_issue_minute)) {
                if w.brief.is_some() {
                    rows.push((String::new(),format!("稿件来自 {}{}",self.character_actions.publications[&w.source].organization,w.brief_receipt(to))));
                }
                let label=if w.accepted.is_some() {"撤回下期采用"}
                    else if self.arrived_wire(q,w) {"选入下期"} else {
                        rows.push((String::new(),format!("已付电稿 · 预计第 {} 日 {} 分到达，线路中断可能误期",
                            w.release()/MINUTES_PER_DAY,w.release()%MINUTES_PER_DAY)));
                        continue;
                    };
                rows.push((format!("edit:{}:{}",w.key(to),w.accepted.is_some()),
                    format!("{label} · {} · 不另收费",self.signed_editorial(&self.character_actions.publications[&w.source],w))));
                continue;
            }
            rows.extend(self.memoir_choice(q).into_iter().map(|(key,label,_)|(key,label)));
            if self.pending_memoir(to,q.next_issue_minute).is_some() {continue;}
            for s in self.character_actions.news.keys() {
                let p=&self.character_actions.publications[s];
                if let Some(w)=self.news_quote(p,q,true) {
                    rows.push((w.key(to),format!("个人购稿 · {} · {} · 稿酬 {} 电费 {} · {} 分后到，须另选刊发{}",
                        self.place_name(&p.place),self.organization_display_name(&p.organization,false),
                        self.organization_currency(owner).amount(FEE),self.organization_currency(owner).amount(w.toll()),w.arrives-now,w.brief_terms())));
                }
            }
        }
        rows
    }

    pub(in crate::formal_bootstrap) fn sign_news_choice(&mut self,owner:&str,key:&str)->io::Result<()> {
        self.ensure_no_incomplete_day()?;
        self.check_leisure()?;
        if key.starts_with("branch:") || key.starts_with("letter:") {return self.sign_letter(owner,key);}
        if key.starts_with("illustrated:") {return self.sign_insert(owner,key);}
        if key.starts_with("gallery:") {return self.sign_gallery(owner,key);}
        if key.starts_with("poster:") {return self.sign_poster(owner,key);}
        if key.starts_with("press:") {return self.sign_brief(owner,key);}
        if key.starts_with("air:"){return self.sign_microphone(owner,key);}
        if key.starts_with("daily") {return self.sign_daily(owner,key);}
        let bad=||invalid("报刊、签署人、时刻或稿费已变化");
        if key.is_empty() || !self.news_choices(owner).iter().any(|(k,_)|k==key) {return Err(bad());}
        let now=self.clock.snapshot().total_minutes;
        for q in self.character_actions.publications.values().filter(|q|q.organization==owner && q.editor==self.player) {
            let to=q.action_id;
            if key.starts_with("memoir:") {
                if let Some((_,_,choice))=self.memoir_choice(q).into_iter().find(|v|v.0==key) {
                    self.character_actions.news.entry(to).or_default().memoir=choice;
                    return Ok(());
                }
            }
            if let Some(m)=q.issues.last().map(|i|i.minute) {
                for listed in [true,false] {
                    if key==format!("list:{to}:{m}:{listed}") {
                        let desk=self.character_actions.news.entry(to).or_default();
                        desk.mandate=None;
                        desk.advertised=(!listed).then_some(m);
                        if !listed {self.review_wire_news(to,m);}
                        return Ok(());
                    }
                }
            }
            if let Some(d)=self.character_actions.news.get_mut(&to) {
                for w in &mut d.orders {
                    if key==format!("edit:{}:{}",w.key(to),w.accepted.is_some()) {
                        w.accepted=w.accepted.is_none().then_some(now);
                        return Ok(());
                    }
                }
            }
            for s in self.character_actions.news.keys() {
                if let Some(w)=self.news_quote(&self.character_actions.publications[s],q,true).filter(|w|w.key(to)==key) {
                    return self.buy_news(to,w);
                }
            }
        }
        Err(bad())
    }

    pub(super) fn validate_wire_news(&self)->io::Result<()> {
        let now=self.clock.snapshot().total_minutes;
        let bad=||invalid("invalid publication wire order");
        for (&to,d) in &self.character_actions.news {
            let q=self.character_actions.publications.get(&to).ok_or_else(bad)?;
            if q.underground || !self.valid_mandate(d,now) || d.memoir.is_some_and(|m|m.signed>now || !self.memoir_valid(q,m)
                || m.edition>q.next_issue_minute || d.orders.iter().any(|w|w.edition==m.edition))
                || d.orders.len()>2 || d.advertised.is_some_and(|m|
                m<0 || m>now || !self.original_issue(to,m) || !self.held_before_retirement(&q.organization,"news_agencies",m/MINUTES_PER_DAY-1)
                || !q.issues.iter().any(|i|i.minute==m && i.paid>0 && i.paper_milli>0)) {return Err(bad());}
            for (i,w) in d.orders.iter().enumerate() {
                let p=self.character_actions.publications.get(&w.source).ok_or_else(bad)?;
                if !self.valid_wire_brief(w,q,p,now) || p.underground || p.editor==q.editor || p.organization==q.organization || p.place==q.place
                    || w.issue<0 || w.sent<w.issue || w.sent>now || w.sent-w.issue>=ISSUE_INTERVAL
                    || w.arrives<=w.sent || w.arrives>=w.edition || w.edition-w.sent>ISSUE_INTERVAL
                    || w.accepted.is_some_and(|m|m<w.arrives || m>w.edition || m>now)
                    || !self.held_before_retirement(&p.organization,"news_agencies",w.issue/MINUTES_PER_DAY-1)
                    || w.original.publication!=w.source || w.original.minute!=w.issue
                    || self.historical_sale(&w.subscriber,&w.original).is_none() || !self.original_issue(w.source,w.issue)
                    || !p.issues.iter().any(|r|r.minute==w.issue && r.paid>0 && r.paper_milli>0)
                    || !q.issues.iter().any(|r|r.minute==w.edition-ISSUE_INTERVAL && r.paid>0 && r.paper_milli>0)
                    || d.orders[..i].iter().any(|old|old.edition==w.edition || old.source==w.source && old.issue==w.issue)
                {return Err(bad());}
                let [a,b]=w.tickets(to);
                if !self.ledger.has_payment_batch(&w.key(to))
                    || self.ledger.payment_minute(&format!("purchase:character-press:{}:{}",w.source,w.issue))!=Some(w.issue)
                    || self.ledger.payment_minute(&format!("purchase:character-press:{to}:{}",w.edition-ISSUE_INTERVAL))!=Some(w.edition-ISSUE_INTERVAL)
                {return Err(bad());}
                for (ticket,payee,amount) in [(a,&p.editor,FEE),(b,&w.station,w.toll())] {
                    if self.ledger.payment_party(&ticket,true)!=Some(q.editor.as_str())
                        || self.ledger.payment_party(&ticket,false)!=Some(payee.as_str())
                        || self.ledger.payment(&ticket).is_none_or(|v|v.amount!=amount || v.minute!=w.sent)
                    {return Err(bad());}
                }
            }
        }
        Ok(())
    }
}
