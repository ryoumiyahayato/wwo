//! The seventh issue is still the original weekly. On the other six days
//! a fresh local close can fund a separate, hand-delivered market sheet.
use super::*;
use crate::formal_ledger::{Ledger,PaymentLeg};
use crate::formal_macro::{MarketScope,TradeBar};

const DAILY:&str="daily_newspapers";
const HOUR:i64=60;
const GOODS:[&str;6]=["wheat","rice","maize","coal","steel","paper"];

#[derive(Default,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct Daily {
    sales:Vec<(String,Reading)>,
    permit:Option<Permit>,
    delivery:Vec<Delivery>,
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Permit { editor:String, issue:i64, signed:i64, limit:i64 }

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Delivery {
    subscription:Reading, issue:i64, minute:i64, center:String, good:String, market:String,
    buyer:String, courier:String, reader:String, paper:i64, wage:i64, price:i64,
}

impl Delivery {
    fn id(&self,press:u64)->String {
        format!("daily:{press}:{}:{}:{}:{}:{}:{}:{}",self.issue,self.minute,self.center,self.good,self.buyer,self.courier,self.reader)
    }
    fn tickets(&self,press:u64)->[String;3] {
        let id=self.id(press);
        [format!("{id}:print"),format!("{id}:route"),format!("{id}:copy")]
    }
}

impl InitialWorld {
    pub(super) fn remember_weekly_sale(&mut self,buyer:&str,r:&Reading) {
        let daily=self.character_actions.daily.entry(r.publication).or_default();
        if daily.sales.last().is_some_and(|(_,s)|s.minute>=r.minute) {return;}
        if daily.sales.len()==2 {daily.sales.remove(0);}
        daily.sales.push((buyer.into(),r.clone()));
        daily.permit=None;
        daily.delivery.clear();
    }

    pub(super) fn daily_receipts(&self)->impl Iterator<Item=String>+'_ {
        self.character_actions.daily.iter().flat_map(|(&id,d)|d.sales.iter().flat_map(|(_,r)|r.tickets())
            .chain(d.delivery.iter().flat_map(move|r|r.tickets(id).into_iter().chain(r.subscription.tickets()))))
    }

    // A cancelled session, missing tape or same-day partial price is not copy.
    fn market_story(&self,center:&str,day:i64,good:&str)->Option<TradeBar> {
        let tape=self.macro_economy.daily_trades(MarketScope::Local(center),good);
        let end=tape.iter().rposition(|(d,_)|*d==day)?;
        if end<1 || tape[end-1].0!=day-1 {return None;}
        let old=tape[end-1].1?;
        let new=tape[end].1?;
        (old.volume>0. && new.volume>0. && old.close>0. && new.close>0.
            && (new.close!=old.close || new.volume!=old.volume)).then_some(new)
    }

    fn stable_copy(&self,p:&Publication,day:i64)->Option<(String,&'static str)> {
        let center=self.stock_center(self.market_unit_at(&p.place)?,&p.place);
        if self.district_population_summary(p.district)?.urban_residents==0 {return None;}
        for good in GOODS {
            if self.market_story(&center,day,good).is_some() && self.market_story(&center,day-1,good).is_some() {
                return Some((center,good));
            }
        }
        None
    }

    fn regular_press(&self,p:&Publication,r:&Reading)->bool {
        let Some(d)=self.character_actions.daily.get(&p.action_id) else {return false};
        d.sales.len()==2 && d.sales[1].1.minute==r.minute && d.sales[0].1.minute+ISSUE_INTERVAL==r.minute
            && d.sales.iter().all(|(_,s)|s.tickets().iter().all(|key|!self.ledger.disputed(key)))
            && p.issues.last().is_some_and(|i|i.minute==r.minute) && self.news_editor(p)
            && self.character.system.language(&p.editor).is_some_and(|l|
                self.character.system.literacy(&p.editor).is_ok_and(|v|v.can_write(l)))
    }

    fn delivery_workers<'a>(&'a self,id:&str,p:&Publication)->impl Iterator<Item=(&'a str,i64)> {
        let place=p.place.clone();
        let editor=p.editor.clone();
        self.organization_members(id).into_iter().filter_map(move|m| {
            let who=m.person;
            if who==editor || who==self.player || m.role!=OrganizationRole::Member
                || self.current_place(who)!=Some(place.as_str()) || !self.personal_signature_available(who)
                || !self.eligible_for_civil_work(who) || self.on_union_strike(who)
                || !self.person_age_years(who).is_ok_and(|a|a>=18) {return None;}
            let job=self.work.contract(&self.work_opening,who)?;
            (job.place==place && job.wage_per_hour>0).then_some((who,job.wage_per_hour))
        })
    }

    fn sheet_price(&self,p:&Publication)->Option<(i64,i64)> {
        let unit=self.market_unit_at(&p.place)?;
        let center=self.stock_center(unit,&p.place);
        let cost=self.retail_quote_at(unit,&center,"paper",p.paper_milli).ok()?.amount_centimes;
        Some((cost,paid_edition(p.paper_milli,cost,true)?.1))
    }

    pub(in crate::formal_bootstrap) fn daily_reading_quote(&self,id:&str)->Option<i64> {
        let (r,p)=self.current_reading(id)?;
        if !self.regular_press(p,r) || !self.reading_budgets().any(|(owner,_)|owner==id)
            || self.local_readers(id,p)==0 || self.delivery_workers(id,p).next().is_none()
            || self.stable_copy(p,self.clock.current_day()).is_none() {return None;}
        Some(self.sheet_price(p)?.1)
    }

    pub(in crate::formal_bootstrap) fn daily_press_site(&self,owner:&str)->bool {
        if self.clock.current_date().year<1910 || !(1..=4).any(|n|self.daily_press_authorized(owner,self.clock.current_day()+n)) {return false;}
        self.character_actions.readings.iter().any(|(buyer,r)| {
            let Some(p)=self.character_actions.publications.get(&r.publication) else {return false};
            p.organization==owner && (p.editor==self.player || self.civic_leader(owner)==Some(p.editor.as_str()))
                && self.daily_reading_quote(buyer).is_some_and(|price|
                self.daily_budget(buyer)>=price && self.sheet_price(p).is_some_and(|(cost,_)|
                    self.delivery_workers(buyer,p).any(|(_,wage)|self.ledger.default_account(&p.editor)
                        .is_some_and(|a|a.available>=cost.saturating_mul(2).saturating_add(wage)))))
        })
    }

    pub(in crate::formal_bootstrap) fn daily_room(&self,buyer:&str)->i64 {
        let Some((_,_,net))=self.civic_research_surplus(buyer) else {return 0};
        let Some(read)=self.approved_member_target(buyer,"reading_budget") else {return 0};

        let Some(r)=self.character_actions.readings.get(buyer) else {return 0};
        // Keep the renewal and never treat this week's prior spending as
        // room under the weekly cap. The separate target is a daily maximum.
        let prior=self.character_actions.daily.get(&r.publication).map_or(0,|desk|desk.delivery.iter()
            .filter(|d|d.buyer==buyer && d.issue==r.minute).fold(0i64,|n,d|n.saturating_add(d.price)));
        let spent=r.price.saturating_mul(r.copies).saturating_add(prior);
        read.limit(net).saturating_sub(spent).saturating_sub(self.foreign_spent(buyer,self.clock.current_day())).max(0)
    }

    fn daily_budget(&self,buyer:&str)->i64 {
        self.approved_member_target(buyer,"daily_reading").map_or(0,|target|target.limit(self.daily_room(buyer)))
    }
}

impl InitialWorld {
    fn daily_permits(&self,owner:&str)->Vec<(String,String,u64,Option<Permit>)> {
        let mut choices=Vec::new();
        let minute=self.clock.snapshot().total_minutes;
        for p in self.publications().filter(|p|p.organization==owner && p.editor==self.player) {
            let Some(d)=self.character_actions.daily.get(&p.action_id) else {continue};
            let Some((_,r))=d.sales.last().filter(|(_,r)|r.live(minute)) else {continue};
            if let Some(permit)=&d.permit {
                choices.push((format!("daily-stop:{}:{}",p.action_id,permit.signed),
                    format!("撤回本周个人增印授权 #{} · 不影响周刊",p.action_id),p.action_id,None));
                continue;
            }
            if !self.technology_known_by(owner,DAILY,minute/MINUTES_PER_DAY) || !self.regular_press(p,r) {continue;}
            let Some((paper,price))=self.sheet_price(p) else {continue};
            let Some(wage)=self.character_actions.readings.iter().filter(|(buyer,s)|
                s.publication==p.action_id && s.minute==r.minute && self.daily_budget(buyer)>=price)
                .filter_map(|(buyer,_)|self.delivery_workers(buyer,p).map(|(_,w)|w).min()).min() else {continue};
            let limit=paper.saturating_add(wage);
            let key=format!("daily:{}:{}:{limit}",p.action_id,r.minute);
            choices.push((key,format!("个人签本周日报 #{} · 每个非正期日编印2小时 · 每日纸款和投递合计至多 {} · 可撤",
                p.action_id,self.organization_currency(owner).amount(limit)),p.action_id,
                Some(Permit{editor:p.editor.clone(),issue:r.minute,signed:minute,limit})));
        }
        choices
    }

    pub(super) fn daily_choices(&self,owner:&str)->Vec<(String,String)> {
        self.daily_permits(owner).into_iter().map(|(k,label,_,_)|(k,label)).collect()
    }

    pub(super) fn sign_daily(&mut self,owner:&str,key:&str)->io::Result<()> {
        let (_,_,id,permit)=self.daily_permits(owner).into_iter().find(|v|v.0==key)
            .ok_or_else(||invalid("本期增印个人授权已失效"))?;
        self.character_actions.daily.get_mut(&id).unwrap().permit=permit;
        Ok(())
    }

    pub(super) fn free_press_shift(&self,who:&str,minute:i64,worked:&BTreeMap<String,String>,actions:&BTreeMap<String,i64>,
        occupied:&BTreeMap<String,i64>,lesson:bool)->bool {
        if actions.contains_key(who) || occupied.contains_key(who) || who==self.player && (lesson || self.player_day.booking.is_some())
            || self.work.industrial.contains_key(who) || self.work.dock.contains_key(who)
            || !self.eligible_for_civil_work(who) || self.on_union_strike(who)
            || self.service.named_target(who).is_some() || !self.personal_signature_available(who)
            || !self.person_age_years(who).is_ok_and(|a|a>=18) {return false;}
        let Some(id)=worked.get(who) else {return self.work.booking(who).is_none()};
        let Some(job)=self.work.contract(&self.work_opening,who) else {return false};
        job.id==*id && self.current_place(who)==Some(job.place.as_str()) && (1..=13).contains(&job.hours)
            && self.work.contract_booking(who).is_some_and(|start|start>=minute-MINUTES_PER_DAY
                && start+job.hours*HOUR<=minute-3*HOUR)
    }

    // Copy closes at 21:00, setting and printing run until 23:00, delivery
    // ends at midnight. Each role fits before eight hours of protected rest.
    fn daily_plan(&self,buyer:&str,minute:i64,worked:&BTreeMap<String,String>,actions:&BTreeMap<String,i64>,
        occupied:&BTreeMap<String,i64>,lesson:bool)->Option<(u64,Delivery)> {
        let (r,p)=self.reading_at(buyer,minute-1)?;
        let desk=self.character_actions.daily.get(&p.action_id)?;
        let date=minute/MINUTES_PER_DAY;
        let day=date-1;
        if day<=r.minute/MINUTES_PER_DAY || minute>p.next_issue_minute || desk.delivery.len()>=6
            || desk.delivery.last().is_some_and(|d|d.minute>=minute)
            || !self.technology_known_by(&p.organization,DAILY,day-1) || !self.regular_press(p,r)
            || self.license_research_stopped(&p.organization) || self.civic_legality(buyer)!=Some(CivicLegality::Legal)
            || self.organization(buyer)?.place!=p.place || !self.organization_operating(buyer)
            || self.require_coordinator(buyer,self.active_coordinator(buyer)?).is_err()
            || !self.free_press_shift(&p.editor,minute,worked,actions,occupied,lesson) {return None;}
        let (paper,price)=self.sheet_price(p)?;
        if price>self.daily_budget(buyer) {return None;}
        let (courier,wage)=self.delivery_workers(buyer,p)
            .filter(|(who,_)|self.free_press_shift(who,minute,worked,actions,occupied,lesson))
            .min_by_key(|&(who,w)|(w,who))?;
        let cost=paper.checked_add(wage)?;
        if !self.daily_press_authorized(&p.organization,date) {return None;}
        if p.editor==self.player {
            let permit=desk.permit.as_ref()?;
            if permit.editor!=self.player || permit.issue!=r.minute || permit.signed>minute-3*HOUR || permit.limit<cost {return None;}
        } else if self.civic_leader(&p.organization)!=Some(p.editor.as_str()) {return None;}
        let reader=self.seated_readers(buyer,r,p)?.into_iter().find(|who|*who!=courier)?;
        if self.ledger.default_account(&p.editor)?.available<cost.checked_add(paper)?
            {return None;}
        let (center,good)=self.stable_copy(p,day)?;
        let market=self.macro_economy.markets().get(self.market_unit_at(&p.place)?)?.id.clone();
        Some((p.action_id,Delivery{subscription:r.clone(),issue:r.minute,minute,center,good:good.into(),market,buyer:buyer.into(),
            courier:courier.into(),reader:reader.into(),paper,wage,price}))
    }

    fn print_daily(&mut self,id:u64,d:&Delivery)->io::Result<()> {
        let bad=||invalid("日报账户或纸价变化");
        let p=&self.character_actions.publications[&id];
        let unit=self.market_unit_at(&p.place).ok_or_else(bad)?.to_owned();
        let quote=self.retail_quote_at(&unit,&d.center,"paper",p.paper_milli)?;
        if quote.amount_centimes!=d.paper {return Err(bad());}
        let seller=Ledger::market_account_id(&d.market);
        let editor=self.ledger.default_account(&p.editor).ok_or_else(bad)?.account_id.to_owned();
        let worker=self.ledger.default_account(&d.courier).ok_or_else(bad)?.account_id.to_owned();
        let from=self.organization_fund(&d.buyer).ok_or_else(bad)?.account_id.to_owned();
        let to=self.organization_fund(&p.organization).ok_or_else(bad)?.account_id.to_owned();
        let reference=format!("organization_transfer:{}",d.buyer);
        let [paper,wage,copy]=d.tickets(id);
        let legs=[
            PaymentLeg{id:&paper,from:&editor,to:&seller,amount:d.paper,kind:"goods",reference:&d.center},
            PaymentLeg{id:&wage,from:&editor,to:&worker,amount:d.wage,kind:"wage",reference:&d.center},
            PaymentLeg{id:&copy,from:&from,to:&to,amount:d.price,kind:"asset_trade",reference:&reference},
        ];
        let ledger=&mut self.ledger;
        let ask=quote.unit_centimes;
        self.macro_economy.sell_existing_stock(&unit,&d.market,quote,ask,|_|ledger.with_market_seller(&d.market,
            |l|l.batch_payment(&d.id(id),&legs,d.minute,&BTreeMap::new())))?;
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn close_daily_press(&mut self,minute:i64,worked:&BTreeMap<String,String>,
        actions:&BTreeMap<String,i64>,occupied:&mut BTreeMap<String,i64>,lesson:bool) {
        if self.character_actions.daily.is_empty() {return;}
        self.character_actions.daily.retain(|_,d|d.sales.last().is_some_and(|(_,s)|minute-s.minute<=2*ISSUE_INTERVAL));
        let buyers:Vec<_>=self.character_actions.readings.keys().filter(|s|
            self.approved_member_target(s,"daily_reading").is_some()).cloned().collect();
        for buyer in buyers {
            let Some((id,d))=self.daily_plan(&buyer,minute,worked,actions,occupied,lesson) else {continue};
            if self.print_daily(id,&d).is_err() {continue;}
            occupied.insert(self.character_actions.publications[&id].editor.clone(),2*HOUR);
            occupied.insert(d.courier.clone(),HOUR);
            self.character_actions.daily.get_mut(&id).unwrap().delivery.push(d);
        }
    }
}

impl InitialWorld {
    pub(super) fn daily_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        let now=self.clock.snapshot().total_minutes;
        for (&id,d) in &self.character_actions.daily {
            let Some(p)=self.character_actions.publications.get(&id).filter(|p|p.organization==owner) else {continue};
            let Some((_,r))=d.sales.last().filter(|(_,r)|r.live(now) && self.printed_public_issue(p,r.minute)
                && r.tickets().iter().all(|k|!self.ledger.disputed(k))) else {continue};
            if let Some(a)=d.permit.as_ref().filter(|a|a.issue==r.minute && !p.closed && a.editor==self.player) {
                out.signed(DAILY,a.signed/MINUTES_PER_DAY,self.place_name(&p.place),"本周非正期日增印授权");
            }
            if let Some(v)=d.delivery.iter().rev().find(|v|v.issue==r.minute && v.minute<=now
                && v.tickets(id).iter().chain(v.subscription.tickets().iter()).all(|k|!self.ledger.disputed(k))) {
                out.used(DAILY,v.minute/MINUTES_PER_DAY,self.place_name(&p.place),1,"份行情已送达");
            }
        }
    }

    pub(super) fn daily_line(&self,id:&str)->Option<String> {
        let (r,p)=self.current_reading(id)?;
        let d=self.character_actions.daily.get(&p.action_id)?.delivery.iter().rev().find(|s|s.buyer==id && s.reader==self.player)?;
        if d.buyer!=id || d.reader!=self.player || d.issue!=r.minute || d.minute>self.clock.snapshot().total_minutes
            || d.tickets(p.action_id).iter().any(|t|self.ledger.disputed(t)) {return None;}
        let day=d.minute/MINUTES_PER_DAY-1;
        let bar=self.market_story(&d.center,day,&d.good)?;
        Some(format!("已送达 · {} · 市场 {} · {} · 第 {} 日收盘 {:.3}，成交量 {:.3} · 第 {} 日21时取稿，次日零时送达",
            self.place_name(&p.place),d.center,d.good,day,bar.close,bar.volume,day))
    }

    pub(super) fn validate_daily(&self)->io::Result<()> {
        let bad=||invalid("invalid daily press edition, subscription, courier or payment");
        let now=self.clock.snapshot().total_minutes;
        let mut busy=std::collections::BTreeSet::new();
        for (&id,d) in &self.character_actions.daily {
            let p=self.character_actions.publications.get(&id).ok_or_else(bad)?;
            let (_,r)=d.sales.last().ok_or_else(bad)?;
            if d.sales.len()>2 || d.delivery.len()>6 || d.sales.windows(2).any(|w|w[0].1.minute>=w[1].1.minute)
                || d.sales.iter().any(|(buyer,s)|s.publication!=id || self.historical_sale(buyer,s).is_none())
                || d.permit.as_ref().is_some_and(|v|v.editor!=p.editor || v.issue!=r.minute || v.limit<=0
                    || v.signed>now || !r.live(v.signed))
                || d.delivery.windows(2).any(|w|w[0].minute>=w[1].minute) {return Err(bad());}
            for row in &d.delivery {
                let day=row.minute/MINUTES_PER_DAY-1;
                if d.sales.len()!=2 || d.sales[0].1.minute+ISSUE_INTERVAL!=r.minute || row.issue!=r.minute
                    || day<=r.minute/MINUTES_PER_DAY || row.minute>now || row.minute%MINUTES_PER_DAY!=0
                    || row.minute-r.minute>ISSUE_INTERVAL || !GOODS.contains(&row.good.as_str())
                    || !self.held_before_retirement(&p.organization,DAILY,day-1)
                    || !busy.insert((&p.editor,day)) || !busy.insert((&row.courier,day)) || row.reader==row.courier
                    || row.reader==p.editor || !self.identities.contains_key(&row.reader)
                    || row.subscription.minute!=row.issue || row.subscription.publication!=id
                    || self.historical_sale(&row.buyer,&row.subscription).is_none()
                    || !self.ledger.has_payment_batch(&row.id(id)) || row.paper<=0 || row.wage<=0
                    || paid_edition(p.paper_milli,row.paper,true).is_none_or(|(_,price)|price!=row.price)
                    || self.market_story(&row.center,day,&row.good).is_none()
                    || self.market_story(&row.center,day-1,&row.good).is_none() {return Err(bad());}
                let [paper,wage,copy]=row.tickets(id);
                let editor=self.ledger.default_account(&p.editor).ok_or_else(bad)?.account_id;
                let courier=self.ledger.default_account(&row.courier).ok_or_else(bad)?.account_id;
                let from=self.organization_fund(&row.buyer).ok_or_else(bad)?.account_id;
                let to=self.organization_fund(&p.organization).ok_or_else(bad)?.account_id;
                if row.tickets(id).iter().any(|key|self.ledger.payment_minute(key)!=Some(row.minute))
                    || !self.ledger.has_payment(&paper,editor,&Ledger::market_account_id(&row.market),row.paper,"goods",&row.center)
                    || !self.ledger.has_payment(&wage,editor,courier,row.wage,"wage",&row.center)
                    || !self.ledger.has_payment(&copy,from,to,row.price,"asset_trade",&format!("organization_transfer:{}",row.buyer))
                {return Err(bad());}
            }
        }
        Ok(())
    }
}
