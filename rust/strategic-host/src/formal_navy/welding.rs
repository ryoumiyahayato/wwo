//! Dockyard calibration. A 900 kg welded section replaces a 1 t riveted
//! assembly. The trial coupons and any rework are additional consumption.
use super::*;
use crate::{formal_clock::MINUTES_PER_DAY as DAY,formal_ledger::{Ledger,PaymentLeg,MAX_AMOUNT},
    formal_macro::LocalInputs,org_core::parliament::{Bill,is_veto}};

const TOPIC:&str="welded_hulls";
#[path="welding/sections.rs"]
mod sections;
#[path="welding/experience.rs"]
mod experience;
const GOODS:[&str;3]=["steel","electricity_service","machinery"];

#[derive(Clone,Copy,PartialEq,Eq,Deserialize,Serialize)]
enum Task { Practice, BreakTest, Root, Cover, Repair, Inspect, Join, Proof }
impl Task {
    fn qty(self)->[i64;3] {
        match self {
            Self::Practice=>[5,20,3], Self::BreakTest=>[1,5,1],
            Self::Root|Self::Cover=>[450,50,2], Self::Repair=>[4,20,1], Self::Inspect=>[1,5,1],
            Self::Join=>[8,40,2],Self::Proof=>[1,10,1],
        }
    }
    fn name(self)->&'static str {
        match self {
            Self::Practice=>"试焊培训",Self::BreakTest=>"试样断口考核",Self::Root=>"首班组焊",
            Self::Cover=>"接班盖面",Self::Repair=>"断班返修",Self::Inspect=>"船段验收",
            Self::Join=>"双段合拢",Self::Proof=>"合拢后验收",
        }
    }
}

impl InitialWorld {
    fn pay_weld(&mut self,owner:&str,port:&str,day:i64,q:Offer,input:&mut LocalInputs)->io::Result<()> {
        let Some(d)=self.naval_port_district(&catalogue()?.ports[port]) else {return Ok(())};
        if input.resources.combine_drivers.contains(&q.pool) || !self.navy.welding.busy.contains(&q.pool)
            || input.classes[0]<=0. || !input.hours.is_finite() || input.hours<8. {return Ok(());}
        let Some(hours)=input.resources.district_budget(d) else {return Ok(())};
        if !hours.is_finite() || *hours<8. {return Ok(());}
        let payer=self.ledger.treasury_account(owner)?;
        let Ok(worker)=self.ledger.opening_class_account(&q.center,0) else {return Ok(())};
        let seller=Ledger::market_account_id(&q.market);
        let wage=8*q.rate;
        let cost=q.total-wage;
        let cash=self.discretionary_cash(owner).saturating_sub(i64::try_from(self.wages.unpaid_for(&payer)).unwrap_or(i64::MAX));
        if q.total>cash || !self.player_directs(owner) && q.total>cash/28
            || self.military_pay_overdue(owner) || self.ledger.opening_cash_available(&payer)?<q.total
            || self.macro_economy.local[&q.center].receipts_due>MAX_AMOUNT-cost
            || self.ledger.room_for_receipt(&worker).unwrap_or(0)<wage
            || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<cost {return Ok(());}
        let idx=self.navy.welding.open(owner,port);
        let item=Shift{day,pool:q.pool.clone(),task:q.task,prices:q.prices,rate:q.rate};
        let new=Section{owner:owner.into(),port:port.into(),center:q.center.clone(),market:q.market.clone(),
            work:Vec::new(),order:None,lost:false};
        let batch=new.batch(&item);
        if self.ledger.has_payment_batch(&batch) || self.ledger.retired_order(&batch) {return Ok(());}
        if let Err(e)=self.review_budget_bill(owner,Bill::Navy(1)) {
            return if is_veto(&e) {Ok(())} else {Err(e)};
        }
        let ledger=&mut self.ledger;
        let lots=GOODS.into_iter().zip(q.task.qty()).collect::<Vec<_>>();
        self.macro_economy.purchase_construction_inputs(&q.unit,&q.center,&lots,|prices|{
            if prices!=q.prices.as_slice() {return Err(invalid("船段工料报价已变"));}
            let pay=format!("{batch}:pay");
            let ids=GOODS.map(|g|format!("{batch}:{g}"));
            let mut legs=vec![PaymentLeg{id:&pay,from:&payer,to:&worker,amount:wage,kind:"wage",reference:&q.pool}];
            for ((g,id),&amount) in GOODS.into_iter().zip(&ids).zip(prices) {
                legs.push(PaymentLeg{id,from:&payer,to:&seller,amount,kind:"goods",reference:g});
            }
            ledger.with_market_seller(&q.market,|l|l.batch_payment(&batch,&legs,day*DAY,&BTreeMap::new()))
        })?;
        *hours-=8.;
        input.hours-=8.;
        let trial=!self.technology_known_by(owner,TOPIC,day-1);
        let b=&mut self.navy.welding;
        b.busy.insert(q.pool);
        let i=idx.unwrap_or_else(||{b.sections.push(new);b.sections.len()-1});
        if let Some(r)=b.lifts.iter_mut().find(|r|r.local==i && r.active()) {
            r.fitting.push(item);
            if r.accepted() {b.permits.remove(port);}
        } else {
            b.sections[i].work.push(item);
            if b.sections[i].accepted() || trial && q.task==Task::BreakTest {b.permits.remove(port);}
            self.observe_yard(i,day);
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn reserve_welding(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()> {
        self.navy.welding.busy.clear();
        self.navy.welding.reserved.clear();
        self.navy.welding.permits.retain(|_,(_,at,_)|day-*at<=28);
        if self.navy.destroyers.is_empty() || crate::calendar::date_at_day(day).0<1928 {return Ok(());}
        let mut sites=BTreeSet::new();
        for (p,(gov,at,_)) in &self.navy.welding.permits {
            if *at<day && self.player_directs(gov) {sites.insert((gov.clone(),p.clone()));}
        }
        for f in self.navy.fleets.values() {
            let gov=&f.government;
            if self.player_directs(gov) || !self.technology_known_by(gov,TOPIC,day-1) && !self.coupon_due(gov,day) {continue;}
            let NavalStation::Port(port)=&f.station else {continue};
            if !self.commissioned_destroyer(&f.id) && !self.navy.destroyers.keys().any(|k|
                self.navy.shipyards[k].port_id==*port && self.navy.fleets[&self.navy.shipyards[k].fleet].government==*gov)
                && self.naval_demand(gov,port) {sites.insert((gov.clone(),port.clone()));}
        }
        for s in &self.navy.welding.sections {
            if !self.player_directs(&s.owner) && (s.occupied()
                || self.navy.welding.joining(&s.owner,&s.port).is_some()) {sites.insert((s.owner.clone(),s.port.clone()));}
        }
        for (gov,port) in sites {
            let player=self.player_directs(&gov);
            if !self.public_works_authorized(&gov,player.then_some(self.player.as_str()))
                || !player && self.fiscal_standing(&gov).is_some_and(|s|s.under_pressure) {continue;}
            let Some(q)=self.weld_offer(&gov,&port,day,false) else {continue};
            if !self.yard_work_allowed(&gov,&port,day,&q)
                || !self.technology_known_by(&gov,TOPIC,day-1) && self.navy.welding.reserved.iter().any(|r|r.0==gov) {continue;}
            if player && self.navy.welding.permits.get(&port).is_none_or(|(o,at,cap)|*o!=gov || *at>=day || *cap<q.total) {continue;}
            let Some(input)=local.get_mut(&q.center) else {continue};
            if input.resources.combine_drivers.contains(&q.pool) || input.hours<8. || !input.hours.is_finite()
                || self.navy.welding.busy.contains(&q.pool) {continue;}
            let Some(d)=self.naval_port_district(&catalogue()?.ports[&port]) else {continue};
            let Some(hours)=input.resources.district_budget(d).filter(|n|n.is_finite() && **n>=8.) else {continue};
            *hours-=8.;
            input.hours-=8.;
            self.navy.welding.busy.insert(q.pool.clone());
            self.navy.welding.reserved.push((gov,port,q.center,q.pool,d));
        }
        Ok(())
    }

    // Generation precedes checkout. Unfilled reservations release all eight
    // hours to the remaining local economy and issue no training certificate.
    pub(in crate::formal_bootstrap) fn settle_welding(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()> {
        for (gov,port,center,pool,d) in std::mem::take(&mut self.navy.welding.reserved) {
            let input=local.get_mut(&center).ok_or_else(||invalid("船段工时预留市场缺失"))?;
            *input.resources.district_budget(d).ok_or_else(||invalid("船段工时预留地缺失"))?+=8.;
            input.hours+=8.;
            let Some(q)=self.weld_offer(&gov,&port,day,true) else {continue};
            if !self.yard_work_allowed(&gov,&port,day,&q) {continue;}
            if q.center!=center || q.pool!=pool || self.player_directs(&gov)
                && self.navy.welding.permits.get(&port).is_none_or(|(o,at,cap)|*o!=gov || *at>=day || *cap<q.total) {continue;}
            self.pay_weld(&gov,&port,day,q,input)?;
        }
        self.navy.welding.busy.clear();
        Ok(())
    }
}

#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Shift {
    day:i64, task:Task, pool:String, prices:[i64;3], rate:i64,
}
#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Section {
    owner:String, port:String, center:String, market:String,
    work:Vec<Shift>, order:Option<String>,
    #[serde(default,skip_serializing_if="std::ops::Not::not")]
    lost:bool,
}

impl Section {
    fn accepted(&self)->bool {self.work.last().is_some_and(|s|s.task==Task::Inspect)}
    fn occupied(&self)->bool {!self.accepted() && self.work.iter().any(|s|s.task==Task::Root)}
    fn batch(&self,s:&Shift)->String {
        format!("yard-weld:{}:{}:{}:{}:{}",self.owner,self.port,s.day,s.pool,s.task.name())
    }
    fn clear(&self,w:&InitialWorld)->bool {
        self.work.iter().all(|s|self.shift_clear(w,s))
    }
    fn shift_clear(&self,w:&InitialWorld,s:&Shift)->bool {
        let b=self.batch(s);
        !w.ledger.disputed(&b) && GOODS.into_iter().chain(["pay"]).all(|g|!w.ledger.disputed(&format!("{b}:{g}")))
    }
}

// Each new section has a fresh qualification. A pool change or a lapse
// of more than four weeks requires a new coupon and destructive test.
#[derive(Default)]
struct Run<'a> {
    last:Option<&'a Shift>, passed:Option<&'a Shift>, root:Option<i64>, covered:bool, repaired:bool,
}
impl<'a> Run<'a> {
    fn next(&self,day:i64,pool:&str)->Task {
        if self.last.is_some_and(|s|s.task==Task::Practice && s.pool==pool && day-s.day<=7) {
            return Task::BreakTest;
        }
        if self.passed.is_none_or(|s|s.pool!=pool || day-s.day>28) {return Task::Practice;}
        let Some(first)=self.root else {return Task::Root};
        if !self.covered {Task::Cover} else if !self.repaired && self.last_cover_gap(first) {Task::Repair}
        else {Task::Inspect}
    }
    fn last_cover_gap(&self,first:i64)->bool {
        self.last.is_some_and(|s|s.day>first+1)
    }
    fn add(&mut self,s:&'a Shift) {
        self.last=Some(s);
        match s.task {
            Task::Practice=>self.passed=None,Task::BreakTest=>self.passed=Some(s),
            Task::Root=>self.root=Some(s.day),Task::Cover=>self.covered=true,
            Task::Repair=>self.repaired=true,Task::Inspect|Task::Join|Task::Proof=>{},
        }
    }
}

#[derive(Default,Deserialize,Serialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Book {
    sections:Vec<Section>,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    lifts:Vec<sections::Lift>,
    // (signatory government, signing day, ceiling per 8h shift)
    permits:BTreeMap<String,(String,i64,i64)>,
    #[serde(skip)]
    busy:BTreeSet<String>,
    #[serde(skip)]
    reserved:Vec<(String,String,String,String,crate::administrative::AdminId)>,
}
impl Book {
    pub(super) fn empty(&self)->bool {self.sections.is_empty() && self.permits.is_empty() && self.lifts.is_empty()}
    fn open(&self,owner:&str,port:&str)->Option<usize> {
        self.sections.iter().rposition(|s|s.owner==owner && s.port==port && s.order.is_none() && !s.lost)
    }
}
struct Offer {
    center:String,market:String,unit:String,pool:String,task:Task,prices:[i64;3],rate:i64,total:i64,
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn yard_shifts(&self)->impl Iterator<Item=&String> {
        self.navy.welding.busy.iter().chain(self.radio_shifts())
    }
    pub(super) fn yard_occupied(&self,port:&str)->bool {
        if !self.navy.welding.lifts.is_empty() && self.port_owner(port)
            .is_some_and(|o|self.navy.welding.joining(&o,port).is_some()) {return true;}
        self.navy.welding.sections.iter().any(|s|s.port==port && s.occupied()
            && self.port_owner(port).as_deref()==Some(&s.owner))
    }
    pub(super) fn weld_shift_reserved(&self,port:&str)->bool{
        self.navy.welding.reserved.iter().any(|p|p.1==port)
    }
    pub(super) fn available_section(&self,owner:&str,port:&str)->Option<usize> {
        let b=&self.navy.welding;
        let i=b.open(owner,port)?;
        let s=&b.sections[i];
        if let Some(r)=b.lift(i) {
            if r.local!=i || !r.accepted() || !r.clear(self,s) {return None;}
        }
        (s.accepted() && s.clear(self)).then_some(i)
    }
    pub(super) fn panel_count(&self,section:Option<usize>)->i64 {
        section.map_or(0,|i|if self.navy.welding.paired(i).is_some() {2}else{1})
    }
    pub(super) fn use_section(&mut self,i:usize,key:&str) {
        if let Some(remote)=self.navy.welding.paired(i) {
            self.navy.welding.sections[remote].order=Some(key.into());
        }
        self.navy.welding.sections[i].order=Some(key.into());
    }

    fn weld_offer(&self,owner:&str,port:&str,day:i64,live:bool)->Option<Offer> {
        if !self.domestic_yard(owner,port) || !self.technology_known_by(owner,"destroyers",day-1)
            || self.navy.shipyards.values().any(|s|s.port_id==port && !s.completed) {return None;}
        let p=&catalogue().ok()?.ports[port];
        let district=self.naval_port_district(p)?;
        let unit=self.market_unit_at(&p.transport_node_id).unwrap_or(&p.market_unit).to_owned();
        let center=self.stock_center(&unit,&p.transport_node_id);
        let market=self.macro_economy.markets().get(&unit)?.id.clone();
        let row=self.macro_economy.local.get(&center)?;
        if !self.local_utility_shift(&center,if live {day}else{day-1}) {return None;}
        let rate=row.paid_sector_work(day*DAY)[1].0.filter(|n|(1..=1_000_000).contains(n))?;
        let pool=self.field_driver(&center,district,day)?;
        let b=&self.navy.welding;
        let mut run=Run::default();
        if let Some(i)=b.open(owner,port) {
            let s=&b.sections[i];
            if s.center!=center || s.market!=market || !s.clear(self) {return None;}
            if s.accepted() && b.joining(owner,port).is_none() {return None;}
            for item in &s.work {run.add(item);}
        }
        let task=if let Some(r)=b.joining(owner,port) {
            let s=&b.sections[r.local];
            if !r.clear(self,s) || !self.technology_known_by(owner,sections::SUBJECT,day-1) {return None;}
            r.next(s,&pool,day)?
        } else {run.next(day,&pool)};
        if live && self.macro_economy.public_kwh(&center)<task.qty()[1] {return None;}
        let mut total=rate*8;
        let mut prices=[0;3];
        for ((g,q),value) in GOODS.into_iter().zip(task.qty()).zip(&mut prices) {
            *value=if !live && g=="electricity_service" {
                (row.goods.get(g)?.price_centimes.checked_mul(q)?+999)/1000
            } else {self.macro_economy.construction_input_quote(&unit,&center,g,q).ok()?};
            total=total.checked_add(*value).filter(|&n|*value>0 && n<=MAX_AMOUNT)?;
        }
        Some(Offer{center,market,unit,pool,task,prices,rate,total})
    }

    pub(in crate::formal_bootstrap) fn welding_record(&self,owner:&str,day:i64)->bool {
        self.navy.destroyers.iter().any(|(key,c)|self.navy.shipyards.get(key).is_some_and(|o|
            o.completed && c.service.delivered.unwrap_or(o.completes_day)<=day
            && self.navy.fleets.get(&o.fleet).is_some_and(|f|f.government==owner)))
    }
    pub(in crate::formal_bootstrap) fn welding_site(&self,owner:&str)->bool {
        let day=self.clock.current_day();
        self.welding_record(owner,day) && self.navy.fleets.values().any(|f|f.government==owner
            && self.weld_offer(owner,&f.home_port_id,day+1,false).is_some())
    }

    pub(super) fn welding_receipts(&self)->impl Iterator<Item=String>+'_ {
        self.navy.welding.sections.iter().enumerate().flat_map(move |(i,s)|s.work.iter()
            .chain(self.navy.welding.lifts.iter().filter(move |r|r.local==i).flat_map(|r|&r.fitting)).flat_map(move |item|{
            let batch=s.batch(item);
            GOODS.into_iter().chain(["pay"]).map(move |g|format!("{batch}:{g}"))
        }))
    }
    pub(super) fn section_used(&self,i:usize,key:&str,owner:&str,port:&str,day:i64)->bool {
        self.navy.welding.sections.get(i).is_some_and(|s|s.owner==owner && s.port==port
            && s.order.as_deref()==Some(key) && s.accepted() && s.work.last().unwrap().day<=day)
    }
    pub(super) fn validate_welding(&self)->io::Result<()> {
        self.validate_welding_studies()?;
        self.validate_yard_trials()?;
        let b=&self.navy.welding;
        if b.empty() {return Ok(());}
        self.validate_lifts()?;
        let ports=&catalogue()?.ports;
        let now=self.clock.current_day();
        for (port,(gov,day,cap)) in &b.permits {
            if !(1..=MAX_AMOUNT).contains(cap) || !(0..=now).contains(day) || now-*day>28
                || ports.get(port).is_none_or(|p|!p.dockyard)
                || !self.technology_known_by(gov,TOPIC,*day) && !self.coupon_eligible(gov,*day+1)
                || b.open(gov,port).is_some_and(|i|b.sections[i].accepted() && b.joining(gov,port).is_none()) {
                return Err(invalid("焊接工令、港口或逐班限额不符"));
            }
        }
        let mut pools=BTreeSet::new();
        let mut shifts=BTreeSet::new();
        let mut occupied=BTreeMap::new();
        for (i,s) in b.sections.iter().enumerate() {
            let Some(first)=s.work.first() else {return Err(invalid("船段无试焊班"))};
            let p=ports.get(&s.port).filter(|p|p.dockyard).ok_or_else(||invalid("船段无船坞"))?;
            let worker=self.ledger.opening_class_account(&s.center,0)?;
            let payer=format!("account:treasury:{}",s.owner);
            let market=Ledger::market_account_id(&s.market);
            let entry=occupied.entry((&s.owner,&s.port)).or_insert(-1i64);
            // The national market catalogue and catchments are installed
            // here, but the saved local inventory is restored later.
            if first.day<=*entry || !self.macro_economy.markets().iter().any(|(unit,v)|
                v.id==s.market && self.stock_center(unit,&p.transport_node_id)==s.center) {
                return Err(invalid("焊接船段重复入库或工料市场不符"));
            }
            let mut run=Run::default();
            let lift=b.lift(i).filter(|r|r.local==i);
            for (n,item) in s.work.iter().chain(lift.into_iter().flat_map(|r|&r.fitting)).enumerate() {
                let day=item.day;
                let batch=s.batch(item);
                let pay=format!("{batch}:pay");
                if !(1..=now).contains(&day) || item.pool.is_empty()
                    || !(1..=1_000_000).contains(&item.rate)
                    || !pools.insert((&item.pool,day)) || !shifts.insert((&s.port,day))
                    || run.last.is_some_and(|prev|prev.day>=day)
                    || n<s.work.len() && (run.last.is_some_and(|prev|prev.task==Task::Inspect) || run.next(day,&item.pool)!=item.task)
                    || !self.technology_known_by(&s.owner,TOPIC,day-1)
                        && (!matches!(item.task,Task::Practice|Task::BreakTest) || !self.coupon_eligible(&s.owner,day)
                            || self.research_committed_from(&s.owner,TOPIC).is_some_and(|d|d<day))
                    || !self.technology_known_by(&s.owner,"destroyers",day-1)
                    || !self.ledger.has_payment_batch(&batch) || self.ledger.payment_minute(&pay)!=Some(day*DAY)
                    || !self.ledger.has_payment(&pay,&payer,&worker,item.rate*8,"wage",&item.pool)
                    || GOODS.into_iter().zip(item.prices).any(|(g,n)|{
                        let id=format!("{batch}:{g}");
                        n<=0 || self.ledger.payment_minute(&id)!=Some(day*DAY)
                            || !self.ledger.has_payment(&id,&payer,&market,n,"goods",g)
                    }) {return Err(invalid("船段培训、考核、返修、工料付款或验收不符"));}
                run.add(item);
            }
            *entry=if s.lost {b.loss_day(i).ok_or_else(||invalid("遗失船段缺运单"))?}
            else if let Some(key)=&s.order {
                if !s.accepted() || self.navy.destroyers.get(key).is_none_or(|c|c.section!=Some(i)
                    && c.section.and_then(|j|b.paired(j))!=Some(i)) {
                    return Err(invalid("船段领用与驱逐舰订单不符"));
                }
                self.ledger.payment_minute(&format!("{key}:steel")).ok_or_else(||invalid("缺少余钢付款"))?/DAY
            } else {i64::MAX};
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn welding_choices(&self,gov:&str)->Vec<(String,String)> {
        let mut out=Vec::new();
        let now=self.clock.current_day();
        if !self.player_directs(gov) {return out;}
        let trial=!self.technology_known_by(gov,TOPIC,now);
        let due=trial && self.coupon_due(gov,now+1);
        if trial && !due && !self.navy.welding.permits.values().any(|r|r.0==gov) {return out;}
        let Ok(c)=catalogue() else {return out};
        self.section_options(gov,&mut out);
        let b=&self.navy.welding;
        let ports=self.navy.fleets.values().filter(|f|f.government==gov).flat_map(|f|
            std::iter::once(&f.home_port_id).chain(match &f.station {NavalStation::Port(p)=>Some(p),_=>None}))
            .chain(b.sections.iter().filter(|s|s.owner==gov && s.order.is_none()).map(|s|&s.port))
            .chain(b.permits.iter().filter(|(_,v)|v.0==gov).map(|(p,_)|p)).collect::<BTreeSet<_>>();
        for port in ports {
            let name=&c.ports[port].name;
            if let Some((_,at,cap))=b.permits.get(port).filter(|v|v.0==gov) {
                out.push((format!("0:{port}"),format!("暂停{name}焊接 · 每班上限{} · 到第{}日 · 在制段仍占船台",
                    self.organization_currency(gov).amount(*cap),at+28)));
            }
            if !self.domestic_yard(gov,port) {continue;}
            if let Some(i)=b.open(gov,port) {
                let s=&b.sections[i];
                if !s.clear(self) {out.push((String::new(),format!("{name}焊接付款争议，暂停领用")));continue;}
                if s.accepted() && b.lift(i).is_some() && b.joining(gov,port).is_none() {continue;}
                if s.accepted() && b.lift(i).is_none() {
                    out.push((String::new(),format!("{name}已存900千克焊接段，下张驱逐舰单少购1000千克钢、船台少占1日")));
                    continue;
                }
                out.push((String::new(),format!("{name}已完成{}，累计{}工时",s.work.last().unwrap().task.name(),s.work.len()*8)));
            }
            let Some(q)=self.weld_offer(gov,port,now+1,false) else {
                out.push((String::new(),format!("{name}暂缺空台、本地合格技工、工价、钢材设备或公用电厂实班")));continue;
            };
            if trial && (!due || !matches!(q.task,Task::Practice|Task::BreakTest)) {continue;}
            let Some(cap)=self.weld_ceiling(&q,trial) else {continue};
            if b.permits.get(port).is_some_and(|v|v.0==gov && v.2>=q.total)
                && self.yard_work_allowed(gov,port,now+1,&q) {continue;}
            if trial {
                out.push((format!("trial:{cap}:{port}"),format!("签{name}单次试样 · 下一班{} · 每班8工时及钢电设备，限{} · 28日内最多试焊与断口考核各一班，失效须重签，不含生产",
                    q.task.name(),self.organization_currency(gov).amount(cap))));
                continue;
            }
            let job=if b.joining(gov,port).is_some() {"双段合拢复验"} else {"驱逐舰焊接段"};
            out.push((format!("{cap}:{port}"),format!("签{name}{job} · 下一班{} · 每班8工时及钢电设备，限{} · 28日内分班考核、施工与验收，断班另付返修，验收后随同港新单领用",
                q.task.name(),self.organization_currency(gov).amount(cap))));
        }
        out
    }
    fn weld_ceiling(&self,q:&Offer,trial:bool)->Option<i64> {
        let mut sum=q.rate*8;
        for (g,n) in GOODS.into_iter().zip(if trial {Task::Practice.qty()} else {[450,50,3]}) {
            let price=if g=="electricity_service" {
                (self.macro_economy.local[&q.center].goods.get(g)?.price_centimes.checked_mul(n)?+999)/1000
            } else {self.macro_economy.construction_input_quote(&q.unit,&q.center,g,n).ok()?};
            sum=sum.checked_add(price)?;
        }
        (q.total..=MAX_AMOUNT).contains(&sum).then_some(sum)
    }
    pub(in crate::formal_bootstrap) fn sign_welding(&mut self,owner:&str,key:&str)->io::Result<()> {
        if key.is_empty() || !self.welding_choices(owner).iter().any(|(k,_)|k==key) {return Err(invalid("船段报价或权限已变"));}
        if key.starts_with("lift:") {return self.order_lift(owner,key);}
        let (cap,port)=key.strip_prefix("trial:").unwrap_or(key).split_once(':').unwrap();
        if cap=="0" {self.navy.welding.permits.remove(port);}
        else {
            if !self.public_works_authorized(owner,Some(&self.player)) {return Err(invalid("缺少国库和施工权限"));}
            self.navy.welding.permits.insert(port.into(),(owner.into(),self.clock.current_day(),cap.parse().unwrap()));
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn welding_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        self.panel_adoption(owner,out);
        if !out.has(TOPIC) {return;}
        let Ok(c)=catalogue() else {return};
        for (port,(o,day,_)) in &self.navy.welding.permits {
            if o==owner {out.signed(TOPIC,*day,&c.ports[port].name,"待逐班试焊、考核、施工和验收");}
        }
        for s in &self.navy.welding.sections {
            if s.owner!=owner || !s.accepted() || !s.clear(self) {continue;}
            let name=&c.ports[&s.port].name;
            out.installed(TOPIC,s.work.last().unwrap().day,name,"900千克焊接段验收");
            if let Some(key)=&s.order {
                let pay=format!("{key}:steel");
                if let Some(m)=self.ledger.payment_minute(&pay).filter(|_|!self.ledger.disputed(&pay)) {
                    out.used(TOPIC,m/DAY,name,1,"件驱逐舰焊接段");
                }
            }
        }
    }
}
