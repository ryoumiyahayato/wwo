//! Paid local switchboard qualification. No wire route, subscriber or
//! operating slot follows from the existence of a telegraph office.
use super::{AdminId,InitialWorld,invalid,MINUTES_PER_DAY as DAY};
use crate::{formal_ledger::{Ledger,PaymentLeg,MAX_AMOUNT},formal_macro::LocalInputs};
use serde::{Deserialize,Serialize};
use std::{collections::{BTreeMap,BTreeSet},io};

#[path="phone_lines.rs"]
mod lines;
#[path="broadcast.rs"]
mod broadcast;
#[path="disc_room.rs"]mod disc;
const POWER:&str="electricity_service";
const TECH:&str="telephone_repeaters";

#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
enum Stage { Wind, Test, Exchange, Bench, Repeater, Loop, Duty, Printer, PrintDuty, Studio, Broadcast, Uplink, Downlink }
const ORDER:[Stage;6]=[Stage::Wind,Stage::Test,Stage::Exchange,Stage::Bench,Stage::Repeater,Stage::Loop];
impl Stage {
    fn label(self)->&'static str {match self {
        Self::Uplink=>"联播送出",Self::Downlink=>"联播接收",
        Self::Studio=>"装专用播音机和移动共听机（铜8 玻璃4 机械4 电6）",Self::Broadcast=>"晚间播报值班（纸1 电6）",
        Self::Printer=>"安装自动接线电传机及试印（铜4 玻璃2 机械2 纸1 电3）",Self::PrintDuty=>"电传值班",Self::Duty=>"长途接线值班",Self::Wind=>"工程员绕线实训",Self::Test=>"带电测阻考核",Self::Exchange=>"本地电话局及一对端机",
        Self::Bench=>"安装专用测线台",Self::Repeater=>"装电子管中继",Self::Loop=>"本地回线带电接通试验",
    }}
    // Model costs. Two distinct 8h qualification shifts like the yard
    // coupons. A local pair uses two field-set material kits, not military
    // inventory. Bench uses the repeater kit. The last 1 kg copper offcut
    // from the repeater goes directly into the local loop jumper.
    fn lots(self)->&'static [(&'static str,i64)] {match self {
        // Two local amplifier sets and two powered proofs, then one
        // powered shift at both ends with a single physical running sheet.
        Self::Studio=>&[("copper",8),("glass",4),("machinery",4),(POWER,6)],
        Self::Uplink|Self::Downlink=>&[("paper",1),(POWER,9)], // Local watch plus one switch duty.
        Self::Broadcast=>&[("paper",1),(POWER,6)],
        Self::Wind=>&[("copper",1),("paper",1)],
        Self::Test=>&[("copper",1),("glass",1),(POWER,3)],
        Self::Exchange=>&[("copper",18),("leather_goods",2),("machinery",8)],
        Self::Bench|Self::Repeater=>&[("copper",4),("glass",2),("machinery",2)],
        // Bench kit plus one powered proof. Each service shift uses a fresh
        // paper lot and one extra power unit to drive the printer.
        Self::Printer=>&[("copper",4),("glass",2),("machinery",2),("paper",1),(POWER,3)],
        Self::PrintDuty=>&[(POWER,4),("paper",1)],
        Self::Loop|Self::Duty=>&[(POWER,3)],
    }}
    fn crew(self)->u64 {match self {Self::Wind|Self::Test|Self::Loop|Self::Duty|Self::PrintDuty|Self::Broadcast=>2,_=>3}}
    fn hours(self)->i64 {self.crew() as i64*8}
}

#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Site { owner:String, district:AdminId, center:String, market:String, pool:String }
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Permit { site:Site, signed:i64, signer:String, step:Stage, limit:i64, #[serde(default,skip_serializing_if="Option::is_none")]link:Option<broadcast::relay::Link> }
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Shift { day:i64, step:Stage, rate:i64, prices:Vec<i64>, permit:Option<Permit> }
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Station { site:Site, work:Vec<Shift> }
#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Network {
    #[serde(default,skip_serializing_if="lines::Lines::empty")]
    trunks:lines::Lines,
    #[serde(default,skip_serializing_if="broadcast::Studios::empty")]
    air:broadcast::Studios,
    #[serde(skip_serializing_if="disc::Rooms::empty")]
    discs:disc::Rooms,
    stations:BTreeMap<String,Station>,
    #[serde(skip_serializing_if="BTreeMap::is_empty")]
    terminals:BTreeMap<String,Shift>,
    permits:BTreeMap<String,Permit>,
    #[serde(skip)] reserved:Vec<(Site,Stage)>,
    #[serde(skip)] occupied:BTreeSet<String>,
}
impl Network {
    pub(super) fn empty(&self)->bool {self.air.empty() && self.discs.empty() && self.terminals.is_empty() && self.stations.is_empty() && self.permits.is_empty() && self.trunks.empty()}
}
impl Site {
    fn batch(&self,day:i64)->String {format!("phone-office:{}:{}:{day}",self.owner,self.center)}
    fn reference(&self,step:Stage)->String {format!("{}:{}:{}:{step:?}:{}",self.center,self.district.index(),self.pool,self.market)}
}
impl Station {
    fn clean(&self,l:&Ledger)->bool {
        self.work.iter().all(|s|{
            let b=self.site.batch(s.day);
            !l.disputed(&b) && !l.disputed(&format!("{b}:pay"))
                && s.step.lots().iter().all(|(g,_)|!l.disputed(&format!("{b}:{g}")))
        })
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn military_phone_bench(&self,o:&str,center:&str,d:AdminId,day:i64,live:bool)->bool{
        self.telegraph.phones.stations.get(center).is_some_and(|station|{
            let s=&station.site;
            s.owner==o && d==s.district && station.work.iter().any(|w|w.step==Stage::Loop && w.day<day)
                && (!live || station.clean(&self.ledger) && self.phone_staff(&s.pool,day,3)
                    && !self.phone_shifts().any(|p|p==&s.pool) && self.phone_mentor(&s.pool)==0)
        })
    }
    fn phone_staff(&self,pool:&str,day:i64,count:u64)->bool {
        let [trade,engineers,_]=self.population.school_qualifications(pool);
        let absent=self.migration_reserved_at(pool)
            .saturating_add(self.population.industrial_school_claims(pool,day))
            .saturating_add(self.research_post(pool,day));
        if engineers<=absent || trade.saturating_sub(engineers)<count-1+absent {return false;}
        let mut adults=0u64;
        for (cohort,definition,n) in self.population.cohorts_in(pool) {
            if self.population.cohort_age_at(cohort,definition,self.clock)
                .is_some_and(|a|a.youngest>=18 && a.oldest.is_some_and(|v|v<=64)) {
                adults+=n.saturating_sub(self.service.cohort_serving(pool,cohort));
            }
        }
        adults.saturating_sub(absent).saturating_sub(self.population.reserved_learners(pool,day))>=count
    }
    fn phone_site(&self,owner:&str,d:AdminId,day:i64)->Option<(Site,Stage)> {
        if self.administration().get(d).is_none_or(|a|a.contested || a.controlling_government_org_id.as_deref()!=Some(owner))
            || !self.technology_known_by(owner,TECH,day-1) || !self.technology_known_by(owner,"civil_telephone",day-1)
            || !self.technology_known_by(owner,"thermionic_triode",day-1) {return None;}
        let b=self.administrative_market_book()?;
        let center=&b.districts.get(&d)?.0;
        let row=self.macro_economy.local.get(center)?;
        let market=&self.macro_economy.markets().get(&row.unit)?.id;
        if self.telegraph.phones.permits.values().any(|p|p.site.center==*center && p.site.owner!=owner) {return None;}
        let prior=self.telegraph.phones.stations.get(center);
        let step=ORDER.get(prior.map_or(0,|s|s.work.len())).copied()
            .or_else(||self.printer_site(owner,center,day).then_some(Stage::Printer))?;
        if prior.is_some_and(|s|s.site.owner!=owner || s.site.district!=d || s.site.market!=*market
            || s.work.last().is_none_or(|w|w.day>=day || s.work.len()<=2 && day-w.day>28) || !s.clean(&self.ledger)){return None;}
        let pool=if let Some(s)=prior {&s.site.pool} else {
            b.pool_markets.iter().find(|(p,c)|*c==center && b.fixed_residence_district(p)==Some(d)
                && b.portions(p,center,1).len()==1 && self.phone_staff(p,day,3))?.0
        };
        if b.pool_markets.get(pool)!=Some(center) || b.fixed_residence_district(pool)!=Some(d)
            || !self.phone_staff(pool,day,step.crew()) {return None;}
        Some((Site{owner:owner.into(),district:d,center:center.clone(),market:market.clone(),pool:pool.clone()},step))
    }

    fn phone_offer(&self,s:&Site,step:Stage,day:i64,live:bool)->Option<(i64,Vec<i64>,i64)> {
        let row=self.macro_economy.local.get(&s.center)?;
        let rate=row.paid_sector_work(day*DAY)[1].0.filter(|n|(1..=1_000_000).contains(n))?;
        let mut total=rate*step.hours();
        let mut prices=Vec::new();
        for &(g,q) in step.lots() {
            if self.org_registry.allocation.stopped(&s.owner,g) {return None;}
            let cost=if g==POWER && !live {
                (row.goods.get(g)?.price_centimes.checked_mul(q)?.checked_add(999)?/1000).max(1)
            } else {
                if g==POWER && self.macro_economy.public_kwh(&s.center)<q {return None;}
                self.macro_economy.construction_input_quote(&row.unit,&s.center,g,q).ok()?
            };
            total=total.checked_add(cost).filter(|v|cost>0 && *v<=MAX_AMOUNT)?;
            prices.push(cost);
        }
        let payer=format!("account:treasury:{}",s.owner);
        let free=self.discretionary_cash(&s.owner).saturating_sub(i64::try_from(self.wages.unpaid_for(&payer)).ok()?);
        (total<=if self.player_directs(&s.owner){free}else{free/28}
            && !self.military_pay_overdue(&s.owner) && self.ledger.opening_cash_available(&payer).ok()?>=total)
            .then_some((rate,prices,total))
    }

    fn phone_authority(&self,gov:&str,p:Option<&Permit>,day:i64)->bool {
        match p {
            Some(p)=>p.site.owner==gov && p.signed<day && day-p.signed<=28 && self.player_directs(gov)
                && p.signer==self.player && self.public_works_authorized(gov,Some(&p.signer)),
            None=>!self.player_directs(gov) && self.public_works_authorized(gov,None)
                && self.fiscal_standing(gov).is_some_and(|s|!s.under_pressure),
        }
    }
    pub(in crate::formal_bootstrap) fn phone_shifts(&self)->impl Iterator<Item=&String> {
        self.telegraph.phones.reserved.iter().flat_map(|(s,t)|std::iter::repeat(&s.pool).take(t.crew() as usize)).chain(self.telegraph.phones.trunks.posts()).chain(self.telegraph.phones.discs.posts())
    }
    pub(in crate::formal_bootstrap) fn phone_mentor(&self,pool:&str)->u64 {
        u64::from(self.telegraph.phones.occupied.contains(pool))
    }
    pub(in crate::formal_bootstrap) fn reserve_phones(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()> {
        let network=&mut self.telegraph.phones;
        network.occupied.clear();
        network.reserved.clear();
        network.permits.retain(|_,p|day-p.signed<=28);
        // Before any hardware has been installed an idle training run
        // lapses. Earned wages and spent supplies are never reversed.
        let permits=&mut network.permits;
        network.stations.retain(|center,r|{
            let keep=r.work.len()>2 || r.work.last().is_some_and(|s|day-s.day<=28);
            if !keep {permits.retain(|_,p|p.site.center!=*center);}
            keep
        });
        if crate::calendar::date_at_day(day-1).0<1914 {return Ok(());}
        let mut sites=network.permits.values().map(|p|(p.site.owner.clone(),p.site.district)).collect::<Vec<_>>();
        for s in network.stations.values().filter(|s|s.work.len()<ORDER.len() || !network.terminals.contains_key(&s.site.center)
            && (day%28==0 || network.terminals.values().any(|t|t.day==day-1))) {
            sites.push((s.site.owner.clone(),s.site.district));
        }
        // Autonomous cabinets consider new installations only in powered
        // centers, once a term. At most two local exchanges for a first link.
        if day%28==0 {sites.extend(self.paired_phone_sites(day));}
        let mut busy=BTreeSet::new();
        for (gov,d) in sites {
            if busy.contains(&gov) {continue;}
            let permit=self.telegraph.phones.permits.get(&gov);
            if !self.phone_authority(&gov,permit,day) {continue;}
            let Some((s,t))=self.phone_site(&gov,d,day) else {continue};
            if self.yard_shifts().any(|p|p==&s.pool) || self.telegraph.phones.occupied.contains(&s.pool)
                || !self.local_utility_shift(&s.center,day-1) {continue;}
            let Some((_,_,cost))=self.phone_offer(&s,t,day,false) else {continue};
            if permit.is_some_and(|p|p.site!=s || p.step!=t || p.limit<cost) {continue;}
            let Some(i)=local.get_mut(&s.center) else {continue};
            let h=t.hours() as f64;
            if i.resources.combine_drivers.contains(&s.pool) || !(i.people*i.classes[0]>=t.crew() as f64)
                || !i.hours.is_finite() || i.hours<h {continue;}
            let Some(hours)=i.resources.civil_budget(d).filter(|a|a.is_finite() && **a>=h) else {continue};
            *hours-=h;
            i.hours-=h;
            busy.insert(gov);
            self.telegraph.phones.occupied.insert(s.pool.clone());
            self.telegraph.phones.reserved.push((s,t));
        }
        self.lay_poles(day,local)?;
        self.reserve_calls(day,local);
        self.reserve_relays(day,local);
        self.reserve_studios(day,local);
        self.reserve_discs(day,local);
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn settle_phones(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()> {
        for (s,t) in std::mem::take(&mut self.telegraph.phones.reserved) {
            let i=local.get_mut(&s.center).ok_or_else(||invalid("电话局市场缺失"))?;
            let h=t.hours() as f64;
            let hours=i.resources.civil_budget(s.district).ok_or_else(||invalid("电话局工时缺失"))?;
            *hours+=h;
            i.hours+=h;
            self.telegraph.phones.occupied.remove(&s.pool);
            if !self.local_utility_shift(&s.center,day){continue;}
            let relay=if matches!(t,Stage::Uplink|Stage::Downlink){
                let Some(plan)=self.planned_relay(&s,t,day) else{continue};
                Some(plan)
            }else{None};
            let air=relay.is_some() || matches!(t,Stage::Studio|Stage::Broadcast);
            let duty=if air{None}else{self.phone_duty(&s,day)};
            let permit=if let Some((_,p))=&relay{p.clone()}else if matches!(t,Stage::Duty|Stage::PrintDuty) {
                if duty.is_none(){continue;}
                None
            } else {
                let permit=self.telegraph.phones.permits.get(&s.owner).cloned();
                if !self.phone_authority(&s.owner,permit.as_ref(),day)
                    || if air{self.telegraph.phones.stations.get(&s.center).and_then(|r|self.broadcast_step(r,day))!=Some(t)}
                        else{self.phone_site(&s.owner,s.district,day)!=Some((s.clone(),t))} {continue;}
                permit
            };
            let Some((rate,prices,total))=self.phone_offer(&s,t,day,true) else {continue};
            if let Some((l,_))=&relay{
                if total>l.caps[usize::from(t==Stage::Downlink)]{continue;}
            }else if permit.as_ref().is_some_and(|p|p.site!=s || p.step!=t || total>p.limit) {continue;}
            if duty.as_ref().is_some_and(|(_,cap)|total>*cap || *cap>total+total/4){continue;}
            let wage=rate*t.hours();
            let Ok(worker)=self.ledger.opening_class_account(&s.center,0) else {continue};
            let payer=self.ledger.treasury_account(&s.owner)?;
            let seller=Ledger::market_account_id(&s.market);
            let b=s.batch(day);
            let node=&self.macro_economy.local[&s.center];
            let unit=node.unit.clone();
            if self.ledger.room_for_receipt(&worker).unwrap_or(0)<wage
                || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<total-wage
                || node.receipts_due>MAX_AMOUNT-(total-wage) || self.ledger.has_payment_batch(&b)
                || self.ledger.retired_order(&b) {continue;}
            let reference=if let Some((l,_))=&relay{l.reference(&s,t)}else if duty.is_some(){self.duty_reference(&s).unwrap_or_else(||s.reference(t))}else{s.reference(t)};
            let pay=format!("{b}:pay");
            let ids=t.lots().iter().map(|(g,_)|format!("{b}:{g}")).collect::<Vec<_>>();
            let ledger=&mut self.ledger;
            self.macro_economy.purchase_construction_inputs(&unit,&s.center,t.lots(),|invoice|{
                if invoice!=prices.as_slice(){return Err(invalid("电话局物料报价变动"));}
                let mut legs=vec![PaymentLeg{id:&pay,from:&payer,to:&worker,amount:wage,kind:"wage",reference:&reference}];
                for (((g,_),id),&amount) in t.lots().iter().zip(&ids).zip(invoice) {
                    legs.push(PaymentLeg{id,from:&payer,to:&seller,amount,kind:"goods",reference:g});
                }
                ledger.with_market_seller(&s.market,|l|l.batch_payment(&b,&legs,day*DAY,&BTreeMap::new()))
            })?;
            *hours-=h;
            i.hours-=h;
            let book=&mut self.telegraph.phones;
            book.occupied.insert(s.pool.clone());
            if let Some((edge,_))=duty {
                book.trunks.log_duty(&edge,s.center,Shift{day,step:t,rate,prices,permit:None});
                continue;
            }
            book.permits.remove(&s.owner);
            if relay.is_some(){book.air.relays.record(&s.center,day);}
            if air{book.air.log(s.center,Shift{day,step:t,rate,prices,permit});continue;}
            if t==Stage::Printer {
                book.terminals.insert(s.center,Shift{day,step:t,rate,prices,permit});
                continue;
            }
            book.stations.entry(s.center.clone()).or_insert_with(||Station{site:s,work:Vec::new()})
                .work.push(Shift{day,step:t,rate,prices,permit});
        }
        self.settle_disc_rooms(day,local)
    }

    pub(in crate::formal_bootstrap) fn phone_receipts(&self)->impl Iterator<Item=String>+'_ {
        self.telegraph.phones.stations.values().flat_map(|s|s.work.iter().map(move |w|format!("{}:pay",s.site.batch(w.day)))).chain(self.phone_line_receipts()).chain(self.duty_receipts()).chain(self.broadcast_receipts()).chain(self.disc_receipts())
            .chain(self.telegraph.phones.terminals.iter().map(|(a,w)|format!("{}:pay",self.telegraph.phones.stations[a].site.batch(w.day))))
    }
    pub(in crate::formal_bootstrap) fn validate_phones(&self)->io::Result<()> {
        let now=self.clock.current_day();
        self.validate_poles()?;
        self.validate_printers()?;
        self.validate_studios()?;
        self.validate_discs()?;
        self.validate_duties()?;
        let mut crews=BTreeSet::new();
        let mut payers=BTreeSet::new();
        for (center,r) in &self.telegraph.phones.stations {
            let site=&r.site;
            if site.center!=*center || r.work.is_empty() || r.work.len()>ORDER.len() || site.pool.is_empty()
                || !self.macro_economy.markets().values().any(|m|m.id==site.market)
                || self.administration().get(site.district).is_none() {return Err(invalid("电话局场址无效"));}
            let payer=format!("account:treasury:{}",site.owner);
            let seller=Ledger::market_account_id(&site.market);
            let worker=self.ledger.opening_class_account(center,0)?;
            let mut last=0;
            for (&step,w) in ORDER.iter().zip(&r.work) {
                let b=site.batch(w.day);
                let pay=format!("{b}:pay");
                if w.day<=last || w.day>now || w.step!=step
                    || matches!(step,Stage::Test|Stage::Exchange) && w.day-last>28 || !(1..=1_000_000).contains(&w.rate)
                    || !crews.insert((&site.pool,w.day)) || !payers.insert((&site.owner,w.day))
                    || ![TECH,"civil_telephone","thermionic_triode"].into_iter().all(|t|self.technology_known_by(&site.owner,t,w.day-1))
                    || !self.ledger.has_payment_batch(&b) || self.ledger.payment_minute(&pay)!=Some(w.day*DAY)
                    || !self.ledger.has_payment(&pay,&payer,&worker,w.rate*step.hours(),"wage",&site.reference(step))
                    || w.prices.len()!=step.lots().len() || w.prices.iter().zip(step.lots()).any(|(&n,(g,_))|{
                        let id=format!("{b}:{g}");
                        n<=0 || self.ledger.payment_minute(&id)!=Some(w.day*DAY)
                            || !self.ledger.has_payment(&id,&payer,&seller,n,"goods",g)
                    }) || w.permit.as_ref().is_some_and(|p|p.site!=*site || p.step!=step || p.signer.is_empty()
                        || p.signed<0 || p.signed>=w.day || w.day-p.signed>28 || p.limit>MAX_AMOUNT
                        || w.prices.iter().try_fold(w.rate*step.hours(),|v,n|v.checked_add(*n)).is_none_or(|v|v>p.limit))
                    {return Err(invalid("电话局实训、装机、试接或工料票不符"));}
                last=w.day;
            }
        }
        let mut pending=BTreeSet::new();
        for (gov,p) in &self.telegraph.phones.permits {
            if p.link.is_some()!=(p.step==Stage::Uplink) || !pending.insert(&p.site.center) || self.telegraph.phones.stations.get(&p.site.center).is_some_and(|s|s.site!=p.site)
                || &p.site.owner!=gov || p.signer.is_empty() || !(0..=now).contains(&p.signed) || now-p.signed>28
                || !(1..=MAX_AMOUNT).contains(&p.limit) || p.site.pool.is_empty()
                || self.administration().get(p.site.district).is_none()
                || ORDER.get(self.telegraph.phones.stations.get(&p.site.center).map_or(0,|s|s.work.len()))!=Some(&p.step)
                    && !self.studio_permit(p) && !self.relay_permit(p)
                    && !(p.step==Stage::Printer && !self.telegraph.phones.terminals.contains_key(&p.site.center)
                        && self.telegraph.phones.stations.get(&p.site.center).is_some_and(|s|s.work.len()==ORDER.len())
                        && self.technology_known_by(gov,"teleprinters",p.signed))
                {return Err(invalid("电话局单班授权无效"));}
        }
        Ok(())
    }

    fn phone_menu(&self,gov:&str)->Vec<(String,String,Option<Permit>)> {
        let mut rows=Vec::new();
        let day=self.clock.current_day();
        if !self.player_directs(gov) || !self.public_works_authorized(gov,Some(&self.player)) {return rows;}
        for r in self.telegraph.phones.stations.values().filter(|r|r.site.owner==gov) {
            let state=if !r.clean(&self.ledger) {"票据争议"} else if self.telegraph.phones.terminals.contains_key(&r.site.center) {"自动接线电传机已装"} else if r.work.len()==ORDER.len() {"本地试接完成"}
                else {ORDER[r.work.len()].label()};
            rows.push((String::new(),format!("{} 电话局 {}/6 班 · {state}",r.site.center,r.work.len()),None));
        }
        if let Some(p)=self.telegraph.phones.permits.get(gov) {
            rows.push((format!("cancel:{}:{}:{}",p.site.center,p.signed,p.limit),
                format!("撤销 {} {} 单班令 · 第{}日止",p.site.center,p.step.label(),p.signed+28),None));
            return rows;
        }
        rows.extend(self.studio_menu(gov));
        rows.extend(self.relay_menu(gov,day));
        if !self.technology_known_by(gov,TECH,day){return rows;}
        let Some(book)=self.administrative_market_book() else{return rows};
        let mut seen=BTreeSet::new();
        for (&d,(center,_)) in &book.districts {
            if seen.contains(center) {continue;}
            let Some((s,t))=self.phone_site(gov,d,day+1) else {continue};
            if !self.local_utility_shift(center,day) {continue;}
            let Some((_,_,limit))=self.phone_offer(&s,t,day+1,false) else {continue};
            seen.insert(center);
            let key=format!("{}:{}:{day}:{limit}",s.reference(t),d.index());
            let label=format!("{center} · {} · {} 人各8小时 · 单班上限 {limit} 分，28日有效",t.label(),t.crew());
            rows.push((key,label,Some(Permit{link:None,site:s,step:t,signed:day,signer:self.player.clone(),limit})));
        }
        rows
    }
    pub(in crate::formal_bootstrap) fn phone_choices(&self,gov:&str)->Vec<(String,String)> {
        self.phone_menu(gov).into_iter().map(|(k,label,_)|(k,label)).chain(self.wire_choices(gov)).chain(self.lease_menu(gov).into_iter().map(|(k,label,_)|(k,label))).collect()
    }
    pub(in crate::formal_bootstrap) fn sign_phone(&mut self,gov:&str,key:&str)->io::Result<()> {
        if key.starts_with("disc-stop:") || key.starts_with("disc-let:"){return self.sign_lease(gov,key);}
        if key.starts_with("call:"){return self.sign_call(gov,key);}
        if key.starts_with("line:") || key.starts_with("line-stop:"){return self.sign_wire(gov,key);}
        let (_,_,p)=self.phone_menu(gov).into_iter().find(|(k,_,_)|!key.is_empty() && k==key)
            .ok_or_else(||invalid("电话局单班报价或权限已变"))?;
        if let Some(p)=p {self.telegraph.phones.permits.insert(gov.into(),p);}
        else {self.telegraph.phones.permits.remove(gov);}
        Ok(())
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn repeater_installation(&self,owner:&str)->Option<(i64,&str)> {
        self.telegraph.phones.stations.values().filter(|s|s.site.owner==owner && s.clean(&self.ledger))
            .filter_map(|s|s.work.last().filter(|w|w.step==Stage::Loop).map(|w|(w.day,s.site.center.as_str())))
            .max()
    }
}
