//! A booked ore train belongs to its original works serial even after cession.
use super::*;
use crate::{formal_clock::MINUTES_PER_DAY,formal_ledger::TRANSPORT_ACCOUNT,
    formal_macro::SettlementMode,transport::operations::BulkRoute};

const TOPIC:&str="heavy_haul_rail";
#[path="signals.rs"]
mod signals;

#[derive(Default,Deserialize,Serialize)]
#[serde(default,deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct Book {
    pending:BTreeMap<u64,Vec<Trip>>,
    first:BTreeMap<String,Trip>,
    latest:BTreeMap<u64,Trip>,
    signed:BTreeMap<u64,(i64,i64)>,
    installed:BTreeMap<u64,Install>,
    used:BTreeMap<u64,Trip>,
    #[serde(default,skip_serializing_if="signals::Signals::empty")]
    signals:signals::Signals,
}

#[derive(Clone,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Trip {
    edge:String,owner:String,serial:u64,upkeep:i64,
    reservation:u64,shipment:String,buyer:String,fare:i64,
    load:u32,ordinary:u32,service:u32,arrived:Option<i64>,
}

#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Install {
    source:Trip, day:i64, prices:[i64;3],
}

impl Book {
    pub(in crate::formal_bootstrap) fn empty(&self)->bool {
        self.pending.is_empty() && self.first.is_empty() && self.latest.is_empty()
            && self.signed.is_empty() && self.installed.is_empty() && self.used.is_empty() && self.signals.empty()
    }
    fn trips(&self)->impl Iterator<Item=&Trip> {
        self.pending.values().flatten().chain(self.first.values()).chain(self.latest.values())
            .chain(self.used.values()).chain(self.installed.values().map(|i|&i.source))
    }
}

impl Trip {
    fn batch(&self)->String {format!("corridor-upkeep:{}:{}",self.serial,self.upkeep)}
    fn ticket(&self)->String {format!("carriage:{}",self.reservation)}
    fn paid(&self,l:&Ledger)->bool {
        self.fare>0 && l.has_payment(&self.ticket(),&self.buyer,TRANSPORT_ACCOUNT,self.fare,"freight",&self.shipment)
    }
    fn clear(&self,l:&Ledger)->bool {
        self.paid(l) && !l.disputed(&self.shipment) && !l.disputed(&format!("goods:{}",self.shipment))
            && !l.disputed(&self.ticket()) && l.payment(&format!("held-refund:{}",self.reservation)).is_none()
            && !l.disputed(&self.batch()) && ["steel","railway_equipment","lumber"].iter()
                .all(|g|!l.disputed(&format!("{}:{g}",self.batch())))
    }
}

fn batch(serial:u64)->String {format!("ore-track:{serial}")}

// One strengthening set per additional tonne slot. Use the corridor's
// steel, track equipment and sleepers, plus one eight-hour fitting shift.
fn materials(t:&Trip)->[(&'static str,i64);3] {
    let n=i64::from(t.service-t.ordinary);
    [("railway_equipment",1000*n),("steel",500*n),("lumber",650*n)]
}
fn hours(t:&Trip)->i64 {8*i64::from(t.service-t.ordinary)}

#[allow(clippy::too_many_arguments)]
fn fit_rail_kit(economy:&mut crate::formal_macro::MacroEconomy,ledger:&mut Ledger,local:&mut BTreeMap<String,LocalInputs>,
    w:&CorridorWork,minute:i64,id:String,site:&str,lots:[(&str,i64);3],hours:i64,prices:[i64;3],total:i64)->io::Result<bool> {
    let payer=w.payer();
    let Some(input)=local.get_mut(&w.center) else {return Ok(false)};
    let Some(budget)=input.resources.district_budget(w.district.unwrap()) else {return Ok(false)};
    let time=hours as f64;
    let wage=hours*w.hourly_wage;
    if input.classes[0]<=0. || input.hours.min(*budget)<time {return Ok(false);}
    let Some(to)=ledger.default_account(&format!("cohort:producers:{}:0",w.center)) else {return Ok(false)};
    let market=economy.markets()[&w.unit].id.clone();
    let seller=Ledger::market_account_id(&market);
    if to.cash>MAX_AMOUNT-wage || economy.local[&w.center].receipts_due>MAX_AMOUNT-(total-wage)
        || ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<total-wage {return Ok(false);}
    let worker=to.account_id.to_owned();
    economy.purchase_construction_inputs(&w.unit,&w.center,&lots,|costs|{
        if costs!=prices.as_slice() {return Err(invalid("轨料报价发生变化。"));}
        let ids=lots.map(|(g,_)|format!("{id}:{g}"));
        let pay=format!("{id}:wage");
        let mut legs=costs.iter().zip(&lots).zip(&ids).map(|((&amount,&(good,_)),id)|
            PaymentLeg{id,from:&payer,to:&seller,amount,kind:"goods",reference:good}).collect::<Vec<_>>();
        legs.push(PaymentLeg{id:&pay,from:&payer,to:&worker,amount:wage,kind:"wage",reference:site});
        ledger.with_market_seller(&market,|l|l.batch_payment(&id,&legs,minute,&BTreeMap::new()))
    })?;
    input.hours-=time;
    *budget-=time;
    Ok(true)
}

impl InitialWorld {
    fn rail_open(&self,edge:&str,w:&CorridorWork)->bool {
        if !w.completed() || w.canal || w.concession.is_some() || w.arrears!=0 || self.corridor_paused(w) {return false;}
        let net=self.transport.network();
        let Some(seg)=net.segment(edge) else {return false};
        !seg.prototype_only && seg.mode==TransportMode::Rail
            && net.availability(edge).is_some_and(|a|a.open && a.cause.is_none() && a.capacity_units==seg.profile.capacity_units)
            && [&seg.from,&seg.to].iter().all(|s|self.works_district(s).is_some_and(|d|
                self.fiscal_district_owner(d)==Some(w.government.as_str()) && self.administration().get(d)
                    .is_some_and(|a|!a.contested && a.occupation!=crate::administrative::Occupation::Occupied)))
    }
    pub(in crate::formal_bootstrap) fn upgraded_ore_route(&self,good:&str,path:&BulkRoute)->Option<BulkRoute> {
        let b=&self.technology_v2.rail;
        if good!="iron_ore" || b.installed.is_empty() {return None;}
        self.transport.ore_route(path,|edge|{
            let w=self.finance.works.get(edge)?;
            let i=b.installed.get(&w.serial)?;
            let id=batch(w.serial);
            (i.day<self.clock.current_day() && self.rail_open(edge,w) && i.source.owner==w.government && !self.ledger.disputed(&id)
                && ["steel","railway_equipment","lumber","wage"].iter().all(|g|!self.ledger.disputed(&format!("{id}:{g}"))))
                .then_some((w.serial,i.source.service-i.source.ordinary))
        })
    }
    pub(in crate::formal_bootstrap) fn note_rail_dispatch(&mut self,shift:Option<crate::transport::operations::Meeting>) {
        if self.finance.works.is_empty() {return;}
        self.note_meeting(shift);
        let Some(row)=self.macro_economy.last_rail_order().filter(|r|r.commodity=="iron_ore") else {return};
        let Some(c)=row.carriage.as_ref().filter(|c|!c.held && !c.returning && c.fare_centimes>0
            && matches!(c.settlement,SettlementMode::OpenMarket)) else {return};
        let Some(plan)=self.transport.plan(c.reservation) else {return};
        let load=plan.load_units();
        let mut trips=Vec::new();
        for (index,leg) in plan.route().legs.iter().enumerate() {
            if leg.mode!=TransportMode::Rail {continue;}
            let edge=&leg.segment_id;
            let Some(w)=self.finance.works.get(edge) else {continue};
            let Some(cap)=self.transport.service_capacity(edge,&leg.from) else {continue};
            if cap.service_limit<=cap.cargo_limit || load<cap.cargo_limit || load>cap.service_limit
                || load>cap.cargo_limit && plan.heavy.get(&index)!=Some(&(w.serial,cap.cargo_limit)) || !self.rail_open(edge,w)
                || trips.iter().any(|t:&Trip|t.serial==w.serial) {continue;}
            let t=Trip{edge:edge.clone(),owner:w.government.clone(),serial:w.serial,upkeep:w.last_day,
                reservation:c.reservation,shipment:row.id.clone(),
                buyer:Ledger::market_account_id(&self.macro_economy.markets()[&row.destination].id),
                fare:c.fare_centimes,load,ordinary:cap.cargo_limit,service:cap.service_limit,arrived:None};
            if self.ledger.has_payment_batch(&t.batch()) && t.clear(&self.ledger) {trips.push(t);}
        }
        if !trips.is_empty() {self.technology_v2.rail.pending.insert(c.reservation,trips);}
    }
    fn land_ore(&mut self,day:i64) {
        let b=&mut self.technology_v2.rail;
        if b.pending.is_empty() {return;}
        for row in self.macro_economy.last_arrivals() {
            let Some(c)=&row.carriage else {continue};
            let Some(trips)=b.pending.remove(&c.reservation) else {continue};
            if row.commodity!="iron_ore" || c.held || c.returning || row.received_units()<=0. {continue;}
            for mut t in trips {
                if row.id!=t.shipment || c.fare_centimes!=t.fare || !t.clear(&self.ledger) {continue;}
                t.arrived=Some(day);
                if t.load>t.ordinary {
                    b.used.insert(t.serial,t);
                } else {
                    b.first.entry(t.owner.clone()).or_insert_with(||t.clone());
                    b.latest.insert(t.serial,t);
                }
            }
        }
        b.pending.retain(|id,_|self.transport.plan(*id).is_some() && self.transport.held(*id).is_none());
    }
    pub(in crate::formal_bootstrap) fn rail_record(&self,owner:&str,day:i64)->bool {
        self.technology_v2.rail.first.get(owner).is_some_and(|t|t.owner==owner && t.arrived.is_some_and(|d|d<=day))
    }
    fn recent_ore(&self,t:&Trip,day:i64)->bool {
        t.arrived.is_some_and(|d|d<=day && day-d<=90) && t.clear(&self.ledger)
            && self.finance.works.get(&t.edge).is_some_and(|w|w.serial==t.serial && w.government==t.owner
                && self.rail_open(&t.edge,w))
    }
    pub(in crate::formal_bootstrap) fn rail_study_site(&self,owner:&str)->bool {
        self.technology_v2.rail.latest.values().any(|t|t.owner==owner && self.recent_ore(t,self.clock.current_day()))
    }
    fn quote_track(&self,t:&Trip,w:&CorridorWork)->Option<([i64;3],i64)> {
        self.quote_rail_kit(w,materials(t),hours(t))
    }
    fn quote_rail_kit(&self,w:&CorridorWork,lots:[(&str,i64);3],hours:i64)->Option<([i64;3],i64)> {
        let mut prices=[0;3];
        let mut total=hours.checked_mul(w.hourly_wage)?;
        for ((good,qty),price) in lots.into_iter().zip(&mut prices) {
            *price=self.macro_economy.construction_input_quote(&w.unit,&w.center,good,qty).ok()?;
            if *price<=0 {return None;}
            total=total.checked_add(*price)?;
        }
        (total<=MAX_AMOUNT).then_some((prices,total))
    }
    pub(super) fn settle_rail_loads(&mut self,day:i64,minute:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()> {
        self.land_ore(day);
        let b=&mut self.technology_v2.rail;
        b.signed.retain(|_,(d,_)|day-*d<=28);
        let mut acted=BTreeSet::new();
        self.settle_signals(day,minute,local,&mut acted)?;
        for (&serial,t) in &self.technology_v2.rail.latest {
            let owner=&t.owner;
            if self.technology_v2.rail.installed.contains_key(&serial) || acted.contains(owner)
                || !self.technology_known_by(owner,TOPIC,day-1) || !self.recent_ore(t,day) {continue;}
            let w=&self.finance.works[&t.edge];
            let player=self.player_directs(owner);
            if w.last_day!=day || !self.public_works_authorized(owner,player.then_some(self.player.as_str()))
                || self.allocation_room(owner)==0 {continue;}
            let Some((prices,total))=self.quote_track(t,w) else {continue};
            let payer=w.payer();
            let cash=self.discretionary_cash(owner).saturating_sub(i64::try_from(self.wages.unpaid_for(&payer)).unwrap_or(i64::MAX));
            if total>cash || if player {self.technology_v2.rail.signed.get(&serial).is_none_or(|&(d,n)|d>=day || n<total)}
                else {total>cash/28} {continue;}
            if !fit_rail_kit(&mut self.macro_economy,&mut self.ledger,local,w,minute,batch(serial),&t.edge,materials(t),hours(t),prices,total)? {continue;}
            acted.insert(owner.clone());
            self.technology_v2.rail.installed.insert(serial,Install{source:t.clone(),day,prices});
            self.technology_v2.rail.signed.remove(&serial);
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn rail_receipts(&self)->impl Iterator<Item=String>+'_ {
        let b=&self.technology_v2.rail;
        b.trips().flat_map(|t|[t.batch(),t.ticket(),t.shipment.clone(),format!("goods:{}",t.shipment)])
            .chain(b.installed.keys().copied().map(batch))
            .chain(b.signals.receipts())
    }

    fn valid_rail_trip(&self,t:&Trip,ore:bool)->bool {
        let Some(w)=self.finance.works.get(&t.edge) else {return false};
        let Some(at)=self.ledger.payment_minute(&t.ticket()) else {return false};
        let Some(seg)=self.transport.network().segment(&t.edge) else {return false};
        let day=at/MINUTES_PER_DAY;
        if w.serial!=t.serial || w.government!=t.owner || w.canal || !w.completed() || w.concession.is_some()
            || t.ordinary==0 || t.service<t.ordinary || t.service>seg.profile.capacity_units || t.load==0
            || ore && (t.service==t.ordinary || !(t.ordinary..=t.service).contains(&t.load) || t.upkeep>day)
            || !t.paid(&self.ledger) || !self.ledger.has_payment_batch(&t.batch()) || !(0..=self.clock.current_day()).contains(&t.upkeep)
            || t.arrived.is_some_and(|d|!(day..=self.clock.current_day()).contains(&d)) {return false;}
        let seller=Ledger::market_account_id(&self.macro_economy.markets()[&w.unit].id);
        w.lots(true).iter().all(|&(good,_)|{
            let id=format!("{}:{good}",t.batch());
            self.ledger.payment(&id).is_some_and(|p|p.minute/MINUTES_PER_DAY==t.upkeep && p.amount>0
                && self.ledger.has_payment(&id,&w.payer(),&seller,p.amount,"goods",good))
        })
    }

    fn valid_track(&self,serial:u64,i:&Install)->bool {
        let t=&i.source;
        let Some(w)=self.finance.works.get(&t.edge) else {return false};
        let id=batch(serial);
        let Some(worker)=self.ledger.default_account(&format!("cohort:producers:{}:0",w.center)) else {return false};
        let pay=format!("{id}:wage");
        let seller=Ledger::market_account_id(&self.macro_economy.markets()[&w.unit].id);
        serial==t.serial && t.load==t.ordinary && (1..=self.clock.current_day()).contains(&i.day)
            && t.arrived.is_some_and(|d|d<=i.day && i.day-d<=90)
            && self.technology_known_by(&t.owner,TOPIC,i.day-1) && self.ledger.has_payment_batch(&id)
            && self.ledger.payment_minute(&pay)==Some(i.day*MINUTES_PER_DAY)
            && self.ledger.has_payment(&pay,&w.payer(),&worker.account_id,hours(t)*w.hourly_wage,"wage",&t.edge)
            && materials(t).into_iter().zip(i.prices).all(|((g,_),n)|{
                let key=format!("{id}:{g}");
                n>0 && self.ledger.payment_minute(&key)==Some(i.day*MINUTES_PER_DAY)
                    && self.ledger.has_payment(&key,&w.payer(),&seller,n,"goods",g)
            })
    }

    pub(in crate::formal_bootstrap) fn validate_rail_upgrades(&self)->io::Result<()> {
        let b=&self.technology_v2.rail;
        let now=self.clock.current_day();
        self.validate_signals()?;
        if b.trips().any(|t|!self.valid_rail_trip(t,true))
            || b.first.iter().any(|(owner,t)|t.owner!=*owner || t.arrived.is_none() || t.load!=t.ordinary)
            || b.latest.iter().any(|(&s,t)|t.serial!=s || t.load!=t.ordinary || t.arrived.is_none_or(|d|!self.rail_record(&t.owner,d)))
            || b.pending.iter().any(|(&id,ts)|ts.is_empty() || ts.iter().any(|t|t.reservation!=id || t.arrived.is_some()))
            || b.signed.iter().any(|(s,&(d,n))|!(0..=now).contains(&d) || now-d>28 || !(1..=MAX_AMOUNT).contains(&n)
                || b.installed.contains_key(s) || b.latest.get(s).is_none_or(|t|!self.technology_known_by(&t.owner,TOPIC,d)))
            || b.installed.iter().any(|(&s,i)|!self.valid_track(s,i))
            || b.used.iter().any(|(&s,t)|t.serial!=s || t.arrived.is_none() || t.load<=t.ordinary
                || b.installed.get(&s).is_none_or(|i|t.load-t.ordinary>i.source.service-i.source.ordinary
                    || self.ledger.payment_minute(&t.ticket()).is_none_or(|m|m/MINUTES_PER_DAY<=i.day))) {
            return Err(invalid("重载矿车、工区改造或收货记录与原付款不符。"));
        }
        let mut booked=BTreeSet::new();
        for id in self.transport.reservation_ids() {
            let Some(plan)=self.transport.plan(id).filter(|p|!p.heavy.is_empty()) else {continue};
            booked.insert(id);
            for (&index,&(serial,ordinary)) in &plan.heavy {
                if b.installed.get(&serial).is_none_or(|i|plan.departure_minute()/MINUTES_PER_DAY<=i.day
                    || plan.route().legs.get(index).is_none_or(|l|l.segment_id!=i.source.edge)
                    || plan.load_units()<=ordinary || plan.load_units()-ordinary>i.source.service-i.source.ordinary
                    || self.ledger.payment_minute(&format!("carriage:{id}")).is_none_or(|m|m/MINUTES_PER_DAY<=i.day)) {
                    return Err(invalid("重载预约不符已付的本区段改造。"));
                }
            }
        }
        if !booked.is_empty() {
            for id in self.macro_economy.reservation_ids() {booked.remove(&id);}
            if !booked.is_empty() {return Err(invalid("重载矿车缺对应现货单。"));}
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn rail_choices(&self,owner:&str)->Vec<(String,String)> {
        let mut rows=Vec::new();
        if !self.player_directs(owner) {return rows;}
        self.signal_choices(owner,&mut rows);
        let b=&self.technology_v2.rail;
        let now=self.clock.current_day();
        for (&serial,t) in &b.latest {
            if t.owner!=owner || b.installed.contains_key(&serial) {continue;}
            if let Some(&(d,n))=b.signed.get(&serial) {
                rows.push((format!("{serial}:0"),format!("撤回重载改造 · {} · 第{}日截止 · 限{}",t.edge,d+28,self.organization_currency(owner).amount(n))));
            } else if self.recent_ore(t,now) && self.technology_known_by(owner,TOPIC,now)
                && self.public_works_authorized(owner,Some(&self.player)) {
                let w=&self.finance.works[&t.edge];
                if let Some((_,n))=self.quote_track(t,w) {
                    rows.push((format!("{serial}:{n}"),format!("签重载改造 · {} · 矿车每列{}吨至最多{}吨，仍受全程最低限重 · 铁路设备、钢材、枕木及{}工时 · 28日限{}",
                        t.edge,t.ordinary,t.service,hours(t),self.organization_currency(owner).amount(n))));
                } else {rows.push((String::new(),format!("重载改造 · {} · 轨料不足，暂不能签发",t.edge)));}
            }
        }
        rows
    }
    pub(in crate::formal_bootstrap) fn sign_track(&mut self,owner:&str,key:&str)->io::Result<()> {
        if key.is_empty() || !self.rail_choices(owner).iter().any(|(k,_)|k==key) {return Err(invalid("铁路改造条件已变。"));}
        if let Some(key)=key.strip_prefix("box:") {return self.sign_signal(key);}
        let (serial,cap)=key.split_once(':').unwrap();
        let s=serial.parse::<u64>().unwrap();
        let orders=&mut self.technology_v2.rail.signed;
        if cap=="0" {orders.remove(&s);} else {orders.insert(s,(self.clock.current_day(),cap.parse().unwrap()));}
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn rail_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        self.signal_adoption(owner,out);
        if !out.has(TOPIC) {return;}
        let b=&self.technology_v2.rail;
        for (s,&(day,_)) in &b.signed {
            if let Some(t)=b.latest.get(s).filter(|t|t.owner==owner) {out.signed(TOPIC,day,&t.edge,"待铺设重轨");}
        }
        for i in b.installed.values().filter(|i|i.source.owner==owner) {
            out.installed(TOPIC,i.day,&i.source.edge,format!("每列增载上限{}吨",i.source.service-i.source.ordinary));
        }
        for t in b.used.values().filter(|t|t.owner==owner && t.clear(&self.ledger)) {
            if let Some(d)=t.arrived {out.used(TOPIC,d,&t.edge,i64::from(t.load),"吨位");}
        }
    }
}
