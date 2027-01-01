//! A current weekly issue, never a general licence or a new ideology score.
//! The publisher's original purchase owns the paper. A separate signed
//! transfer pays for access to copies from that run only.
#[path="adoption.rs"]
mod adoption;
#[path="cinema.rs"]pub(super) mod cinema;
#[path="air.rs"]
pub(super) mod air;
#[path="arts.rs"]
mod arts;
#[path="war_literature.rs"]
mod memoir;
use memoir::Memoir;
#[path = "daily.rs"]
pub(super) mod daily;
#[path = "post.rs"]
pub(super) mod post;
#[path = "evening.rs"]
mod evening;
#[path="spoken.rs"]
pub(super) mod spoken;
#[path="guest_author.rs"]
pub(super) mod guest;
#[path = "agency.rs"]
pub(super) mod agency;
#[path = "reading_practice.rs"]
pub(super) mod practice;
use super::{InitialWorld, Ideology, Publication, PublicationIssue, ISSUE_INTERVAL, MINUTES_PER_DAY};
use crate::formal_bootstrap::organization_registration::{CivicLegality, FundPayment, OrganizationRole};
use crate::formal_save::invalid;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reading {
    publication:u64,
    minute:i64,
    offset:i64,
    copies:i64,
    readers:i64,
    price:i64,
    cheap:bool,
    room:bool,
    #[serde(default,skip_serializing_if="Option::is_none")]
    teaching:Option<i64>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    report:Option<Report>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    memoir:Option<Memoir>,
    // Signed local circulation pool. Legacy transfers have no practice proof.
    #[serde(default,skip_serializing_if="Option::is_none")]
    pool:Option<i64>,
}

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Report { disputed:bool }

impl Reading {
    fn order(&self)->String {
        let mut order=format!("reading_{}_{}_{}_{}_{}_{}_{}_{}",self.publication,self.minute,self.offset,
            self.copies,self.readers,self.price,u8::from(self.cheap),u8::from(self.room));
        if let Some(report)=&self.report {order.push_str(if report.disputed {"_r1"} else {"_r0"});}
        if let Some(n)=self.teaching { order.push_str(&format!("_class_{n}")); }
        if let Some(m)=self.memoir {order.push_str(&m.stamp());}
        if let Some(n)=self.pool {order.push_str(&format!("_pool_{n}"));}
        order
    }
    fn live(&self,now:i64)->bool { self.minute<=now && now-self.minute<ISSUE_INTERVAL }
}

// Use the original 10 g meeting handout and 5 g office sheet conventions.
// One half of the run is left to the original public distribution. Simulation
// prices include a unit of distribution work for the full-size edition.
fn edition(issue:&PublicationIssue, cheap:bool)->Option<(i64,i64)> {
    paid_edition(issue.paper_milli,issue.paid,cheap)
}

fn paid_edition(paper:i64,paid:i64,cheap:bool)->Option<(i64,i64)> {
    if !(1..=1000).contains(&paper) || paid<=0 {return None;}
    // One market unit is a tonne. One thousandth is a kilogram.
    let run=paper*1000/if cheap {5} else {10};
    let price=paid/run+i64::from(paid%run!=0)+i64::from(!cheap);
    Some((run/2,price))
}

fn topic(ideology:Ideology)->&'static str {
    match ideology {
        Ideology::Liberal=>"liberalism", Ideology::Conservative=>"conservatism",
        Ideology::Socialist=>"socialism", Ideology::Militarist=>"militarism",
        Ideology::Nationalist=>"nationalism",
    }
}

impl InitialWorld {
    pub(super) fn expire_readings(&mut self,now:i64) {
        self.close_guest_terms(now);
        self.expire_post(now);
        self.expire_wire_news(now);
        self.character_actions.readings.retain(|_,r|r.live(now));
    }

    fn printed_public_issue(&self,p:&Publication,minute:i64)->bool {
        if p.underground {return false;}
        let reference=format!("character-press:{}:{minute}",p.action_id);
        let receipt=format!("purchase:{reference}");
        self.ledger.has_purchase(&p.editor,&reference) && !self.ledger.disputed(&receipt)
            && self.ledger.payment(&receipt).is_some_and(|v|v.minute==minute
                && p.issues.iter().any(|i|i.minute==minute && i.paper_milli>0 && i.paid==v.amount && v.amount>0))
    }

    // A shared fund proves chronology, not which member paid for a
    // particular sheet. No subscriber gets access to the underlying entries.
    fn reporting_subject(&self,p:&Publication,minute:i64)->Option<bool> {
        use crate::formal_bootstrap::market_party::OrgId;
        let owner=&p.organization;
        let day=minute/MINUTES_PER_DAY;
        if p.closed || self.current_place(&p.editor)!=Some(p.place.as_str())
            || !self.organization_operating(owner) || self.civic_legality(owner)!=Some(CivicLegality::Legal)
            || self.organization(owner)?.place!=p.place || !self.printed_public_issue(p,minute)
            || !self.character.system.can_read(&p.editor,self.character.system.language(&p.editor)?)
        {return None;}
        match self.effective_organization_role(owner,&p.editor)? {
            OrganizationRole::Coordinator if self.require_coordinator(owner,&p.editor).is_ok()=>(),
            OrganizationRole::Member if self.technology_known_by(owner,"member_audits",day-1)=>(),
            _=>return None,
        }
        let id=OrgId::new(owner).ok()?;
        let earliest=minute.saturating_sub(crate::formal_bootstrap::ai::REVIEW_DAYS*MINUTES_PER_DAY);
        let mut paper=None;
        let mut fees=Vec::new();
        for r in self.ledger.org_fund_receipts(&id) {
            if r.minute<earliest || r.minute>minute || r.amount<=0 {continue;}
            if r.incoming && r.kind=="service_fee" && (r.id.starts_with("member-dues:") && r.reference==owner
                || r.reference.strip_prefix("organization_dues:")==Some(owner.as_str())) {
                fees.push((r.minute,self.ledger.disputed(r.id)));
            }
            if !r.incoming && r.kind=="purchase" && !self.ledger.disputed(r.id) {
                let Some((order,_))=r.reference.strip_prefix("organization_goods:").and_then(|s|s.split_once(':')) else{continue};
                if ["office","activity"].into_iter().any(|key|
                    self.printed_invoice(owner,key,order).is_some_and(|(m,k)|m==r.minute && k==r.id)) {
                    paper=Some(paper.unwrap_or(0_i64).max(r.minute));
                }
            }
        }
        let at=paper?;
        fees.into_iter().filter(|(minute,_)|*minute<=at).map(|(_,disputed)|disputed).max()
    }

    pub(in crate::formal_bootstrap) fn reporting_opportunity(&self,owner:&str,unresolved:bool)->bool {
        let now=self.clock.snapshot().total_minutes;
        if !self.technology_known_by(owner,"cheap_press",now/MINUTES_PER_DAY) {return false;}
        self.character_actions.publications.values().filter(|p|p.organization==owner && !p.closed && !p.underground)
            .any(|p|p.issues.last().is_some_and(|i|i.minute<=now && now-i.minute<ISSUE_INTERVAL
                && (!unresolved || self.technology_known_by(owner,"investigative_reporting",i.minute/MINUTES_PER_DAY-1))
                && self.reporting_subject(p,i.minute).is_some_and(|disputed|!unresolved || disputed)))
    }

    fn local_readers(&self,buyer:&str,p:&Publication)->i64 {
        let Some(language)=self.character.system.language(&p.editor) else {return 0};
        self.organization_members(buyer).into_iter().filter(|m|
            matches!(m.role,OrganizationRole::Member|OrganizationRole::Coordinator)
                && m.person!=p.editor && self.current_place(m.person)==Some(p.place.as_str())
                && self.character.system.can_read(m.person,language)).count() as i64
    }

    // The same rotating seats serve the discussion and editorial reference.
    // Seats are allocated now. Matching headcount does not prove past attendance.
    fn seated_readers<'a>(&'a self,id:&str,r:&Reading,p:&Publication)->Option<Vec<&'a str>> {
        let language=self.character.system.language(&p.editor)?;
        let mut readers=self.organization_members(id).into_iter().filter_map(|m|
            (matches!(m.role,OrganizationRole::Member|OrganizationRole::Coordinator)
                && m.person!=p.editor && self.current_place(m.person)==Some(p.place.as_str())
                && self.character.system.can_read(m.person,language)).then_some(m.person)).collect::<Vec<_>>();
        readers.sort_unstable();
        readers.dedup();
        let n=r.pool?;
        if n<=0 || readers.len() as i64!=n {return None;}
        readers.rotate_left((r.minute/ISSUE_INTERVAL).rem_euclid(n) as usize);
        readers.truncate(r.readers as usize);
        Some(readers)
    }

    // A discussion can identify a common workplace, never sign for a worker.
    // Do not combine isolated seats from different clubs or different issues.
    pub(in crate::formal_bootstrap) fn shop_reading_cases(&self)->BTreeMap<String,Vec<Vec<String>>> {
        let mut cases=BTreeMap::<String,Vec<Vec<String>>>::new();
        let year=self.research_foundation().society.topics["workers_self_management"].reference_year;
        let day=self.clock.current_day();
        if crate::calendar::date_at_day(day).0<i64::from(year){return cases;}
        for id in self.character_actions.readings.keys(){
            let Some((r,p))=self.current_reading(id) else{continue};
            let issued=r.minute/MINUTES_PER_DAY;
            if crate::calendar::date_at_day(issued).0<i64::from(year) || p.closed || p.underground
                || !self.technology_known_by(id,"works_councils",issued-1)
                || self.reprinted_source(r).map_or(p.ideology,|s|s.ideology)!=Ideology::Socialist
                || !self.organization(id).is_some_and(|o|o.place==p.place &&
                    o.kind==crate::formal_bootstrap::organization_registration::OrganizationKind::LaborUnion)
                || self.civic_legality(id)!=Some(CivicLegality::Legal) || !self.organization_operating(id)
                || self.civic_legality(&p.organization)!=Some(CivicLegality::Legal)
                || r.tickets().iter().any(|t|self.ledger.disputed(t))
                || !self.reading_budgets().any(|(owner,_)|owner==id) {continue;}
            let Some(seats)=self.seated_readers(id,r,p) else{continue};
            let mut groups=BTreeMap::<String,(Vec<String>,bool)>::new();
            for who in seats {
                if let Some(b)=self.work.factory_staff.get(who).filter(|b|
                    b.end<=self.clock.snapshot().total_minutes && self.factory_employee(&b.operator,who)) {
                    let Some(market)=b.center.as_ref().and_then(|k|self.macro_economy.local.get(k)) else{continue};
                    let Some(pay)=market.factory_worker_pay(who,&b.site,b.end) else{continue};
                    let Some(firm)=self.organization(&b.operator).and_then(|o|o.firm.as_ref()) else{continue};
                    if pay.hours==0 || market.factory_operator(&b.site,b.end)!=Some(b.operator.as_str())
                        || pay.ordinary_due==0 && pay.private_paid==0 {continue;}
                    let group=groups.entry(firm.clone()).or_default();
                    group.0.push(who.to_owned());
                    group.1|=pay.ordinary_paid<pay.ordinary_due;
                    continue;
                }
                let Some(job)=self.work.contract(&self.work_opening,who) else{continue};
                if job.place!=p.place || self.work_opening.manager_job(&job.id).is_some()
                    || job.hours<=0 || job.wage_per_hour<=0 {continue;}
                let late=self.wages.oldest_unpaid_day(who,&job.employer).is_some_and(|d|d<=day);
                if !late && !(0..7).any(|i|day>=i && self.wages.dock_pay(who,&job.id,day-i)
                    .is_some_and(|(_,paid,_)|paid>0)){continue;}
                let group=groups.entry(job.employer.clone()).or_default();
                group.0.push(who.to_owned());
                group.1|=late || self.enterprises.stopped.contains(&job.employer);
            }
            for (firm,(workers,affected)) in groups{
                if affected && workers.len()>=2 {cases.entry(firm).or_default().push(workers);}
            }
        }
        cases
    }

    fn employed_reader(&self,person:&str,place:&str,minute:i64)->bool {
        let Some(job)=self.work.contract(&self.work_opening,person) else {return false};
        if job.place!=place || job.id.starts_with("manager:") {return false;}
        let day=self.clock.current_day();
        self.ledger.personal_receipts(person).take_while(|r|r.minute>=minute).any(|r|{
            r.incoming && r.kind=="wage" && r.amount>0 && !self.ledger.disputed(r.id)
                && (minute/MINUTES_PER_DAY..=day).any(|d|r.reference==format!("work:{d}:{person}:{}",job.id))
        })
    }

    pub(in crate::formal_bootstrap) fn local_elector_discussion(&self,id:&str,
        local:&crate::formal_bootstrap::market_party::OrgId)->bool {
        let Some((r,p))=self.current_reading(id) else{return false};
        let year=self.research_foundation().society.topics["anti_colonialism"].reference_year;
        crate::calendar::date_at_day(r.minute/MINUTES_PER_DAY).0>=i64::from(year)
            && self.civic_legality(&p.organization)==Some(CivicLegality::Legal)
            && self.organization_operating(&p.organization)
            && self.seated_readers(id,r,p).is_some_and(|v|v.into_iter()
                .filter(|who|self.domiciled_elector(local,who)).take(2).count()==2)
    }

    pub(in crate::formal_bootstrap) fn local_conference_partner(&self,id:&str)->Option<(&str,[String;2])> {
        let (r,p)=self.current_reading(id)?;
        if p.closed || p.underground || self.organization(id)?.place!=p.place
            || self.organization(&p.organization)?.place!=p.place || !self.reading_budgets().any(|(buyer,_)|buyer==id)
            || self.seated_readers(id,r,p)?.is_empty() {return None;}
        Some((&p.organization,r.tickets()))
    }

    pub(in crate::formal_bootstrap) fn conference_receipts(&self,id:&str,publisher:&str,
        tickets:&[String;2],opened:i64)->bool {
        let [transfer,paper]=tickets;
        let Some(suffix)=transfer.strip_prefix("organization_fund:reading_") else {return false};
        let mut parts=suffix.split('_');
        let (Some(press),Some(minute))=(parts.next().and_then(|v|v.parse::<u64>().ok()),
            parts.next().and_then(|v|v.parse::<i64>().ok())) else {return false};
        let Some(p)=self.character_actions.publications.get(&press) else {return false};
        let Some(paid)=self.ledger.payment(transfer) else {return false};
        let Some((from,to))=self.organization_fund(id).zip(self.organization_fund(publisher)) else {return false};
        p.organization==publisher && !p.underground && minute>=0 && paid.minute==minute && paid.amount>0
            && (0..=7).contains(&(opened-minute/MINUTES_PER_DAY))
            && *paper==format!("purchase:character-press:{press}:{minute}")
            && self.ledger.has_purchase(&p.editor,&format!("character-press:{press}:{minute}"))
            && self.ledger.payment_minute(paper)==Some(minute)
            && self.ledger.has_payment(transfer,from.account_id,to.account_id,paid.amount,
                "asset_trade",&format!("organization_transfer:{id}"))
    }

    pub(in crate::formal_bootstrap) fn reading_circle(&self,id:&str)->Option<(Ideology,&'static str,Option<&'static str>)> {
        let (r,p)=self.current_reading(id)?;
        if p.closed || self.organization(id)?.place!=p.place || !self.organization_operating(id)
            || self.civic_legality(id)!=Some(CivicLegality::Legal)
            || self.civic_legality(&p.organization)!=Some(CivicLegality::Legal)
            || !self.reading_budgets().any(|(owner,_)|owner==id) {return None;}
        let seated=self.seated_readers(id,r,p)?;
        if seated.len()<2 || self.film_floor(id).or_else(||self.dialogue_floor(id)).is_some() {return None;}
        let topics=&self.research_foundation().society.topics;
        let day=r.minute/MINUTES_PER_DAY;
        let available=|key:&str|topics.get(key).is_some_and(|t|
            i64::from(t.reference_year)<=crate::calendar::date_at_day(day).0 && t.related_practices.is_empty()
                && t.related_research.iter().all(|k|self.technology_known_by(id,k,day-1)));
        let ideology=self.reprinted_source(r).map_or(p.ideology,|s|s.ideology);
        let subject=topic(ideology);
        if !available(subject) {return None;}
        let labour=if ideology!=Ideology::Socialist {None}
            else if available("syndicalism") && seated.iter().any(|who|self.on_union_strike(who)) {Some("syndicalism")}
            else if available("social_democracy") && seated.iter().any(|who|self.employed_reader(who,&p.place,r.minute)) {Some("social_democracy")}
            else {None};
        Some((ideology,subject,labour))
    }
    // Quote one available copy only. Actual subscriptions wait for a new
    // print run and repeat all checks at the then-current price.
    pub(in crate::formal_bootstrap) fn local_reading_quote(&self,id:&str)->Option<i64> {
        let now=self.clock.snapshot().total_minutes;
        let place=&self.organization(id)?.place;
        let actor=self.active_coordinator(id)?;
        self.character_actions.publications.values().filter_map(|p|{
            let i=p.issues.last()?;
            if p.closed || p.underground || p.organization==id || actor==p.editor || &p.place!=place
                || i.minute>now || now-i.minute>=ISSUE_INTERVAL
                || self.civic_organization(&p.organization)?.legality!=CivicLegality::Legal
                || !self.organization_operating(&p.organization) || self.organization_fund(&p.organization).is_none()
                || &self.organization(&p.organization)?.place!=place
                || !self.character.system.can_read(&p.editor,self.character.system.language(&p.editor)?)
                || !self.printed_public_issue(p,i.minute) || self.local_readers(id,p)==0 {return None;}
            let day=i.minute/MINUTES_PER_DAY;
            let article=self.research_foundation().society.topics.get(topic(p.ideology))?;
            if i64::from(article.reference_year)>crate::calendar::date_at_day(day).0 {return None;}
            let (run,price)=edition(i,self.technology_known_by(&p.organization,"cheap_press",day-1))?;
            let sold=self.character_actions.readings.values().filter(|r|r.publication==p.action_id
                && r.minute==i.minute).map(|r|r.offset+r.copies).max().unwrap_or(0);
            (sold+self.postal_sold(p.action_id,i.minute)<run).then_some(price)
        }).min()
    }

    pub(super) fn offer_public_reading(&mut self,p:&Publication,now:i64) {
        self.expire_readings(now);
        if self.civic_organization(&p.organization).is_none_or(|c|c.legality!=CivicLegality::Legal)
            || !self.organization_operating(&p.organization) || self.organization_fund(&p.organization).is_none()
            || self.organization(&p.organization).is_none_or(|o|o.place!=p.place)
            || !self.character.system.language(&p.editor).is_some_and(|l|self.character.system.can_read(&p.editor,l))
        {return;}
        let Some(printed)=self.character_actions.publications.get(&p.action_id) else {return};
        if !self.printed_public_issue(printed,now) {return;}
        let Some(issue)=printed.issues.last() else {return};
        let day=now/MINUTES_PER_DAY;
        let cheap=self.technology_known_by(&p.organization,"cheap_press",day-1);
        let Some((run,price))=edition(issue,cheap) else {return};
        let Some(article)=self.research_foundation().society.topics.get(topic(p.ideology)) else {return};
        if i64::from(article.reference_year)>crate::calendar::date_at_day(day).0 {return;}
        let report=if self.technology_known_by(&p.organization,"investigative_reporting",day-1) {
            self.reporting_subject(printed,now)
        } else {None};
        let memoir=self.pending_memoir(p.action_id,now).filter(|m|
            self.former_combat_editor(p) && self.memoir_valid(p,*m));
        let mut sold=0;
        let buyers=self.reading_budgets().filter(|(id,_)| *id!=p.organization
            && self.organization(id).is_some_and(|o|o.place==p.place && o.kind.accepts_members()))
            .map(|(id,target)|(id.to_owned(),target)).collect::<Vec<_>>();
        for (owner,limit) in buyers {
            if sold==run {break;}
            if !self.organization_operating(&owner)
                || self.character_actions.readings.get(&owner).is_some_and(|r|r.live(now)) {continue;}
            let Some(actor)=self.active_coordinator(&owner).map(str::to_owned) else {continue};
            if actor==p.editor || self.require_coordinator(&owner,&actor).is_err() {continue;}
            let Some(fund)=self.organization_fund(&owner) else {continue};
            let Some(senior)=self.civic_research_senior_cost(&owner,day) else {continue};
            let net=i128::from(fund.available)-i128::from(self.wages.unpaid_for(fund.account_id))
                -i128::from(senior.max(0))-i128::from(self.disputed_civic_budget(&owner));
            let cap=limit.limit((net.max(0)/2) as i64);
            if cap<price {continue;}
            let members=self.local_readers(&owner,p);
            if members==0 {continue;}
            let room=self.technology_known_by(&owner,"public_libraries",day-1);
            // A second reading sitting reuses the same issue in the same place.
            let seats=if room {2} else {1};
            let copies=((members+seats-1)/seats).min(run-sold).min(cap/price);
            let reading=Reading {memoir,publication:p.action_id,minute:now,offset:sold,copies,pool:Some(members),
                readers:members.min(copies*seats),price,cheap,room,report:report.map(|disputed|Report{disputed}),
                teaching:Some(self.teaching_copies(&owner,copies)).filter(|&n|n>0)};
            let order=reading.order();
            let receipt=format!("organization_fund:{order}");
            if self.ledger.payment(&receipt).is_some() || self.ledger.has_payment_batch(&receipt) {continue;}
            if self.post_organization_payment(&order,&owner,&actor,price*copies,
                FundPayment::Transfer{recipient:&p.organization}).is_ok() {
                sold+=copies;
                self.observe_print_sale(&owner,p,&reading);
                self.remember_weekly_sale(&owner,&reading);
                self.character_actions.readings.insert(owner,reading);
            }
        }
        self.send_public_copies(p,now,run,price,sold);
    }

    fn current_reading(&self,id:&str)->Option<(&Reading,&Publication)> {
        self.reading_at(id,self.clock.snapshot().total_minutes)
    }

    fn reading_at(&self,id:&str,minute:i64)->Option<(&Reading,&Publication)> {
        let r=self.character_actions.readings.get(id)?;
        if !r.live(minute) || self.ledger.disputed(&format!("organization_fund:{}",r.order())) {
            return None;
        }
        let p=self.character_actions.publications.get(&r.publication)?;
        self.printed_public_issue(p,r.minute).then_some((r,p))
    }

    // One participation point per distinct local reader, bounded by the existing
    // seven-point weight of a single administrative technique. No new member.
    pub(in crate::formal_bootstrap) fn reading_participation(&self,id:&str)->i32 {
        let (readers,late)=self.current_reading(id).map_or((0,false),|(r,_)|(r.readers as i32,self.late_brief(r)));
        let local=if late {readers.min(7)/2} else {readers};
        (local+i32::from(self.additional_postal_reader(id) || self.news_discussion(id).is_some())).min(7)
    }

    pub(in crate::formal_bootstrap) fn reading_research_sites(&self,id:&str)->[bool;2] {
        if self.character_actions.readings.is_empty()
            || self.organization(id).is_none_or(|o| !o.kind.accepts_members()) {return [false;2];}
        let library=self.current_reading(id).is_some_and(|(_,p)|!p.closed && self.local_readers(id,p)>1)
            && self.reading_budgets().any(|(buyer,_)|buyer==id);
        let press=self.character_actions.readings.keys().any(|buyer|
            self.current_reading(buyer).is_some_and(|(_,p)|p.organization==id && !p.closed
                && self.reading_budgets().any(|(id,_)|id==buyer.as_str())
                && self.local_readers(buyer,p)>0
                && self.current_place(&p.editor)==Some(p.place.as_str())));

        [press,library]
    }

    pub fn local_reading_lines(&self,id:&str)->Vec<String> {

        if !self.player_alive() || !matches!(self.player_organization_role(id),
            Some(OrganizationRole::Member|OrganizationRole::Coordinator)) {return Vec::new();}
        let mut rows=self.postal_lines(id);
        rows.extend(self.cinema_report(id));
        rows.extend(self.film_floor(id).or_else(||self.dialogue_floor(id)));
        if let Some(housing)=self.film_policy_floor(id){
            rows.push(if housing{"实景讨论 · 本区也有住房缺口，可优先审议既有增加公共支出的主张。未指定救助用途。"}
                else{"工地纪录讨论 · 本地实薪读者在场，可优先审议既有加强劳动保障的主张。"}.into());
        }
        if let Some(topic)=self.news_discussion(id){rows.push(format!("阅览会 · 同场观众带来异地实录，增一名未占读席的讨论者 · {topic}"));}
        rows.extend(self.letter_lines(id));
        rows.extend(self.gallery_result(id));
        rows.extend(self.air_line(id));
        rows.extend(self.recording_lines(id));
        if self.current_reading(id).is_some_and(|(r,_)|self.local_room_only(id,r.minute/MINUTES_PER_DAY)){
            rows.push("本会已决议保留本期阅览席，不接异地联播；本地节目照常".into());
        }else if let Some(crowded)=self.paid_relay_objection(id){
            rows.push(format!("会费实购刊本曾接联播 · {} · 可提请会员表决以后是否保留地方席",if crowded{"收听与教学核准上限合计超过共用份额"}else{"未超共用份额"}));
        }
        let Some((r,p))=self.current_reading(id) else {return rows};
        rows.extend(self.arts_result(id,r));
        rows.push(format!("本期订阅 · {} · {} 份 · 单价 {} · 在地读者 {} 人{}",
            if r.cheap {"廉价版"} else {"普通版"},r.copies,self.organization_currency(id).ledger_amount(r.price.into()),
            r.readers,if r.room {" · 两轮阅览"} else {""}));
        if let Some(n)=r.teaching {
            rows.push(format!("夜校教材 · 每晚最多 {} 对师生 · 先读后教",n.min(self.teaching_copies(id,r.copies))));
        }
        if self.player_current_place()!=Some(p.place.as_str())
            || !self.character.system.language(&p.editor).is_some_and(|l|self.can_read_language(l)) {return rows;}
        rows.extend(self.illustrated_line(id,r,p));
        if let Some(row)=self.daily_line(id) {rows.push(row);}
        let archive=&self.research_foundation().society;
        let year=crate::calendar::date_at_day(r.minute/MINUTES_PER_DAY).0;
        if let Some(key)=self.reading_agenda_subject(id) {
            let effect=if key=="pacifism" {"拟请愿反对继续战争，须经会员表决"}
                else if key=="anti_colonialism" {"拟请愿开放本级市政提案权，须先经会员表决"} else {"仅建议议程先后，须经本会审议"};
            rows.push(format!("本地读者讨论 · {} · {effect}",archive.topics[key].name));
        }
        let article=&archive.topics[topic(p.ideology)];
        if i64::from(article.reference_year)<=year {
            rows.push(format!("公刊议题 · {} · {}",article.name,article.limit));
        }
        if let Some(source)=self.reprinted_source(r).filter(|_|self.seated_readers(id,r,p).is_some_and(|v|v.iter().any(|who|*who==self.player.as_str()))) {
            rows.push(self.wire_byline(source,r));
            if self.late_brief(r) {rows.push("本期通稿延误，读报参与权重减半，实到人数不变".into());}
        }
        if let Some(m)=r.memoir.filter(|_|self.seated_readers(id,r,p).is_some_and(|v|v.contains(&self.player.as_str()))) {
            let name=self.person_profile(&p.editor).map_or_else(|_|p.editor.clone(),|v|v.name);
            rows.push(format!("战争文学 · {name} 的战地回忆 · {} · 个人署名",m.voice.title()));
        }
        if let Some(report)=&r.report {
            let subject=if report.disputed {"会费与印纸支出核对，付印时有待核会费"} else {"会费和会务印纸支出核对"};
            rows.push(format!("本期调查 · {subject}"));
            if let Some(work)=archive.practices.get("reportage").filter(|work|
                i64::from(work.reference_year)<=year && work.related_practices.is_empty()
                    && work.related_research.iter().all(|k|self.held_before_retirement(&p.organization,k,r.minute/MINUTES_PER_DAY-1))) {
                rows.push(format!("本地讨论材料 · {} · {subject}",work.name));
            }
        }
        if let Some((_,day,text,issue,_,_))=self.character_actions.local_classes.get(id) {
            if *day==self.clock.current_day() && *issue==r.minute {
                rows.push(format!("双文教学 · {}教材一份，导师备课授课两小时，学员练读一小时",text.label()));
            }
        }
        if let Some(&(day,issue,_,counts,_))=self.character_actions.evening_sites.get(id) {
            if day==self.clock.current_day() && issue==r.minute {
                if counts[10]>0 {rows.push("图片周刊 · 一名尚不能读正文的在岗学员与导师各用一小时，对照现场图和题注加练识字".into());}
                if counts[8]==2 {rows.push("工人合唱团 · 两个工种的在岗教员在本会阅览室各排练一小时，原班不计加课".into());}
                if counts[7]>0 {rows.push("本人到访 · 作者亲签对照译页已供一对师生各加练一小时".into());}
                if counts[6]>0 {rows.push(format!("作品交换 · 异地稿件对照读写 {} 对，每对另用一份实付教材，师生各加一小时",counts[6]));}
                for ((key,reason),count) in [("new_literature","原刊日常语讲读"),("realism","同一雇主的带薪师生讲述工作经历"),("war_literature","原刊亲历者署名战地回忆讲读"),
                    ("literary_modernism","异地署名电稿再印，双语教员优先辅导读不通原文的学员"),
                    ("minority_arts_revival","迁入作者署名新作，本会少数语言在地读者参加讲读，不据此认定族群")]
                    .into_iter().zip(counts) {
                    if count>0 {
                        rows.push(format!("本期夜校备课讨论 · {} · {reason} · {count} 对师生",archive.practices[key].name));
                    }
                }
            }
        }
        rows
    }

    pub(super) fn validate_readings(&self)->io::Result<()> {
        self.validate_visits()?;
        self.validate_reels()?;
        self.validate_print_studies()?;
        self.validate_daily()?;
        self.validate_oral()?;

        self.validate_wire_news()?;
        let bad=||invalid("invalid paid local reading or print run");
        let now=self.clock.snapshot().total_minutes;
        let mut batches=BTreeMap::new();
        for (id,r) in &self.character_actions.readings {
            let p=self.character_actions.publications.get(&r.publication).ok_or_else(bad)?;
            let issue=p.issues.iter().find(|i|i.minute==r.minute).ok_or_else(bad)?;
            let day=r.minute/MINUTES_PER_DAY;
            let (run,price)=edition(issue,r.cheap).ok_or_else(bad)?;
            let from=self.organization_fund(id).ok_or_else(bad)?;
            let to=self.organization_fund(&p.organization).ok_or_else(bad)?;
            let receipt=format!("organization_fund:{}",r.order());
            if r.minute<0 || r.minute>now || p.underground || *id==p.organization
                || self.ledger.payment_minute(&format!("purchase:character-press:{}:{}",p.action_id,r.minute))!=Some(r.minute)
                || self.organization(id).is_some_and(|o|o.place!=p.place)
                || self.organization(&p.organization).is_some_and(|o|o.place!=p.place)
                || r.offset<0 || r.copies<=0 || r.copies>run || r.offset>run-r.copies
                || r.memoir.is_some_and(|m|m.edition!=r.minute || !self.memoir_valid(p,m) || self.reprinted_source(r).is_some())
                || r.report.is_some() && !self.held_before_retirement(&p.organization,"investigative_reporting",day-1)
                || r.teaching.is_some_and(|n|n<=0 || n>r.copies)
                || r.readers<r.copies || r.readers>r.copies*(if r.room {2} else {1})
                || r.pool.is_some_and(|n|r.readers!=n.min(r.copies*if r.room {2} else {1}))
                || r.price!=price || r.cheap!=self.held_before_retirement(&p.organization,"cheap_press",day-1)
                || r.room!=self.held_before_retirement(id,"public_libraries",day-1)
                || self.civic_retirement(id).is_some_and(|v|day>v.day)
                || self.civic_retirement(&p.organization).is_some_and(|v|day>v.day)
                || !self.ledger.has_payment(&receipt,from.account_id,to.account_id,price.checked_mul(r.copies).ok_or_else(bad)?,
                    "asset_trade",&format!("organization_transfer:{id}"))
                || self.ledger.payment_minute(&receipt)!=Some(r.minute)
            {return Err(bad());}
            batches.entry((r.publication,r.minute)).or_insert_with(Vec::new).push((r.offset,r.copies));
        }
        self.validate_post(&mut batches)?;
        for entries in batches.values_mut() {
            entries.sort_unstable();
            let mut total=0;
            for &(start,count) in entries.iter() {
                if start!=total {return Err(bad());}
                total+=count;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tech_reading_finite_run_and_paid_price() {
        let mut issue=PublicationIssue {minute:0,paper_milli:1,paid:0,exposure:0,
            shift_bps:0,reason:String::new(),before:[0;5],after:[0;5]};
        assert_eq!(edition(&issue,true),None);
        issue.paid=1;
        assert_eq!(edition(&issue,false),Some((50,2)));
        assert_eq!(edition(&issue,true),Some((100,1)));
    }
}
