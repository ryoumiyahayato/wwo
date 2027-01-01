//! Interlocking on the two approaches to one junction. A signal box owns
//! no trains: both the new and opposing cargo stay on their original bills.
use super::*;
use crate::transport::operations::{Meeting,Plan};
#[path="signals/time.rs"]
mod time;

const CONTROL:&str="centralized_traffic_control";
// One central desk and two approach relays on the existing railway wire.
const KIT:[(&str,i64);3]=[("railway_equipment",2000),("machinery",1000),("copper",500)];
const HOURS:i64=24;

#[derive(Default,Deserialize,Serialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Signals {
    pending:BTreeMap<u64,Crossing>,
    first:BTreeMap<String,Crossing>,
    latest:BTreeMap<String,Crossing>,
    signed:BTreeMap<String,(i64,i64)>,
    boxes:BTreeMap<String,BoxOrder>,
    used:BTreeMap<String,Crossing>,
    #[serde(skip_serializing_if="BTreeMap::is_empty")]
    times:BTreeMap<String,BTreeMap<String,Vec<Crossing>>>,
}

#[derive(Clone,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Crossing {
    station:String,traffic:Meeting,approach:Trip,opposing:Trip,
}
#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct BoxOrder {source:Crossing,day:i64,prices:[i64;3]}

fn pair(a:u64,b:u64)->String {format!("{}-{}",a.min(b),a.max(b))}
fn box_id(key:&str)->String {format!("rail-signal:{key}")}

impl Signals {
    pub(super) fn empty(&self)->bool {
        self.pending.is_empty() && self.first.is_empty() && self.latest.is_empty()
            && self.signed.is_empty() && self.boxes.is_empty() && self.used.is_empty()
            && self.times.is_empty()
    }
    fn crossings(&self)->impl Iterator<Item=&Crossing> {
        self.pending.values().chain(self.first.values()).chain(self.latest.values())
            .chain(self.boxes.values().map(|i|&i.source)).chain(self.used.values())
            .chain(self.times.values().flat_map(|m|m.values().flatten()))
    }
    pub(super) fn receipts(&self)->impl Iterator<Item=String>+'_ {
        self.crossings().flat_map(|m|[&m.approach,&m.opposing]).flat_map(|t|
            [t.batch(),t.ticket(),t.shipment.clone(),format!("goods:{}",t.shipment)])
            .chain(self.boxes.keys().map(|k|box_id(k)))
    }
}
impl Crossing {
    fn key(&self)->String {pair(self.approach.serial,self.opposing.serial)}
    fn owner(&self)->&str {&self.approach.owner}
    fn day(&self)->Option<i64> {Some(self.approach.arrived?.max(self.opposing.arrived?))}
    fn wait(&self)->i64 {self.traffic.clear-self.traffic.at_junction}
    fn clear(&self,ledger:&Ledger)->bool {self.approach.clear(ledger) && self.opposing.clear(ledger)}
}

impl InitialWorld {
    fn signal_pair(&self,plan:&Plan,m:Meeting)->Option<(&CorridorWork,&CorridorWork)> {
        let a=&plan.route().legs[m.lead];
        let b=&plan.route().legs[m.lead+1];
        let first=self.finance.works.get(&a.segment_id)?;
        let next=self.finance.works.get(&b.segment_id)?;
        if first.government!=next.government || !self.rail_open(&a.segment_id,first)
            || !self.rail_open(&b.segment_id,next) {return None;}
        Some((first,next))
    }
    fn signal_trip(&self,id:u64,w:&CorridorWork,edge:&str)->Option<Trip> {
        let r=self.macro_economy.rail_order(id)?;
        let c=r.carriage.as_ref()?;
        if c.held || c.returning || !matches!(c.settlement,SettlementMode::OpenMarket) {return None;}
        let plan=self.transport.plan(id)?;
        let leg=plan.route().legs.iter().find(|l|l.segment_id==edge)?;
        let cap=self.transport.service_capacity(edge,&leg.from)?;
        let t=Trip{edge:edge.into(),owner:w.government.clone(),serial:w.serial,upkeep:w.last_day,
            reservation:id,shipment:r.id.clone(),fare:c.fare_centimes,
            buyer:Ledger::market_account_id(&self.macro_economy.markets()[&r.destination].id),
            load:plan.load_units(),ordinary:cap.cargo_limit,service:cap.service_limit,arrived:None};
        (self.ledger.has_payment_batch(&t.batch()) && t.clear(&self.ledger)).then_some(t)
    }
    pub(in crate::formal_bootstrap) fn coordinate_new_train(&self,plan:&mut Plan)->Option<Meeting> {
        let b=&self.technology_v2.rail.signals;
        if b.boxes.is_empty() {return None;}
        for lead in 0..plan.route().legs.len().saturating_sub(1) {
            let Some(mut m)=self.transport.meet_on_rail(plan,lead) else {continue};
            let Some((a,z))=self.signal_pair(plan,m) else {continue};
            let key=pair(a.serial,z.serial);
            let Some(order)=b.boxes.get(&key) else {continue};
            let id=box_id(&key);
            if order.day>=self.clock.current_day() || self.ledger.disputed(&id)
                || KIT.iter().any(|(g,_)|self.ledger.disputed(&format!("{id}:{g}")))
                || self.ledger.disputed(&format!("{id}:wage"))
                || self.signal_trip(m.opposing,z,&plan.route().legs[lead+1].segment_id).is_none() {continue;}
            if self.transport.delay_approach(plan,&mut m) {return Some(m);}
        }
        None
    }
    pub(super) fn note_meeting(&mut self,shift:Option<Meeting>) {
        if self.finance.works.len()<2 {return;}
        let Some(c)=self.macro_economy.last_rail_order().and_then(|s|s.carriage.as_ref()) else {return};
        let Some(plan)=self.transport.plan(c.reservation) else {return};
        for lead in 0..plan.route().legs.len().saturating_sub(1) {
            let Some(m)=shift.map_or_else(||self.transport.meet_on_rail(plan,lead),|m|(m.lead==lead).then_some(m)) else {continue};
            let Some((a,z))=self.signal_pair(plan,m) else {continue};
            let legs=&plan.route().legs;
            let Some(approach)=self.signal_trip(c.reservation,a,&legs[lead].segment_id) else {continue};
            let Some(opposing)=self.signal_trip(m.opposing,z,&legs[lead+1].segment_id) else {continue};
            let e=Crossing{station:legs[lead].to.clone(),traffic:m,approach,opposing};
            self.technology_v2.rail.signals.pending.insert(c.reservation,e);
            break;
        }
    }
    fn land_meetings(&mut self,day:i64) {
        let b=&mut self.technology_v2.rail.signals;
        if b.pending.is_empty() {return;}
        let arrivals=self.macro_economy.last_arrivals().iter().filter_map(|row|{
            let c=row.carriage.as_ref()?;
            (!c.held && !c.returning && row.received_units()>0.).then_some((c.reservation,row.id.as_str()))
        }).collect::<BTreeMap<_,_>>();
        let mut comparisons=Vec::new();
        for (id,mut x) in std::mem::take(&mut b.pending) {
            if !x.clear(&self.ledger) {continue;}
            for t in [&mut x.approach,&mut x.opposing] {
                if t.arrived.is_none() && arrivals.get(&t.reservation)==Some(&t.shipment.as_str()) {t.arrived=Some(day);}
            }
            if x.day().is_none() {
                if [&x.approach,&x.opposing].iter().all(|t|t.arrived.is_some() ||
                    self.macro_economy.rail_order(t.reservation).is_some_and(|r|r.id==t.shipment
                        && r.carriage.as_ref().is_some_and(|c|!c.held && !c.returning))) {
                    b.pending.insert(id,x);
                }
            } else if x.traffic.shifted {
                b.used.insert(x.key(),x);
            } else {
                b.first.entry(x.owner().into()).or_insert_with(||x.clone());
                comparisons.push(x.clone());
                b.latest.insert(x.key(),x);
            }
        }
        for x in comparisons {self.compare_arrivals(x);}
    }
    fn signal_site(&self,x:&Crossing,day:i64)->bool {
        x.day().is_some_and(|d|d<=day && day-d<=90) && x.clear(&self.ledger)
            && [&x.approach,&x.opposing].iter().all(|t|self.finance.works.get(&t.edge)
                .is_some_and(|w|w.serial==t.serial && self.rail_open(&t.edge,w)))
    }
    pub(in crate::formal_bootstrap) fn control_site(&self,owner:&str)->bool {
        self.technology_v2.rail.signals.latest.values().any(|x|x.owner()==owner && self.signal_site(x,self.clock.current_day()))
    }
    pub(in crate::formal_bootstrap) fn control_record(&self,owner:&str,day:i64)->bool {
        self.technology_v2.rail.signals.first.get(owner).is_some_and(|x|x.owner()==owner && x.day().is_some_and(|d|d<=day))
    }
    pub(super) fn settle_signals(&mut self,day:i64,minute:i64,local:&mut BTreeMap<String,LocalInputs>,acted:&mut BTreeSet<String>)->io::Result<()> {
        self.land_meetings(day);
        self.technology_v2.rail.signals.signed.retain(|_,(d,_)|day-*d<=28);
        for (key,x) in &self.technology_v2.rail.signals.latest {
            let owner=x.owner();
            let player=self.player_directs(owner);
            if acted.contains(owner) || self.technology_v2.rail.signals.boxes.contains_key(key)
                || !self.technology_known_by(owner,CONTROL,day-1) || !self.signal_site(x,day)
                || !self.public_works_authorized(owner,player.then_some(self.player.as_str()))
                || self.allocation_room(owner)==0 {continue;}
            let w=&self.finance.works[&x.approach.edge];
            if w.last_day!=day || self.finance.works[&x.opposing.edge].last_day!=day {continue;}
            let Some((prices,total))=self.quote_rail_kit(w,KIT,HOURS) else {continue};
            let payer=w.payer();
            let cash=self.discretionary_cash(owner).saturating_sub(i64::try_from(self.wages.unpaid_for(&payer)).unwrap_or(i64::MAX));
            if total>cash || if player {self.technology_v2.rail.signals.signed.get(key).is_none_or(|&(d,n)|d>=day || n<total)}
                else {total>cash/28} {continue;}
            if !fit_rail_kit(&mut self.macro_economy,&mut self.ledger,local,w,minute,box_id(key),&x.station,KIT,HOURS,prices,total)? {continue;}
            self.technology_v2.rail.signals.boxes.insert(key.clone(),BoxOrder{source:x.clone(),day,prices});
            self.technology_v2.rail.signals.signed.remove(key);
            acted.insert(owner.into());
        }
        Ok(())
    }

    fn valid_crossing(&self,x:&Crossing)->bool {
        let a=&x.approach;
        let z=&x.opposing;
        let m=x.traffic;
        let Some(at)=self.ledger.payment_minute(&a.ticket()) else {return false};
        if a.serial==z.serial || a.reservation==z.reservation || a.owner!=z.owner || z.reservation!=m.opposing
            || !self.valid_rail_trip(a,false) || !self.valid_rail_trip(z,false)
            || m.other_load!=z.load || u64::from(a.load)+u64::from(z.load)<=u64::from(m.capacity)
            || m.capacity==0 || m.conflict_start<0 || m.conflict_start>at || at>m.at_junction
            || m.at_junction>=m.clear || self.ledger.payment_minute(&z.ticket()).is_none_or(|n|n>m.conflict_start)
            || [a,z].iter().any(|t|t.upkeep>at/MINUTES_PER_DAY
                || t.arrived.is_some_and(|d|d*MINUTES_PER_DAY<m.clear)) {return false;}
        let net=self.transport.network();
        net.segment(&a.edge).is_some_and(|s|s.to==x.station || s.bidirectional && s.from==x.station)
            && net.segment(&z.edge).is_some_and(|s|s.bidirectional && (s.to==x.station || s.from==x.station)
                && m.capacity<=s.profile.capacity_units)
    }

    fn valid_signal_box(&self,key:&str,i:&BoxOrder)->bool {
        let x=&i.source;
        let Some(w)=self.finance.works.get(&x.approach.edge) else {return false};
        let Some(worker)=self.ledger.default_account(&format!("cohort:producers:{}:0",w.center)) else {return false};
        let seller=Ledger::market_account_id(&self.macro_economy.markets()[&w.unit].id);
        let id=box_id(key);
        let pay=format!("{id}:wage");
        x.key()==key && !x.traffic.shifted && (1..=self.clock.current_day()).contains(&i.day)
            && x.day().is_some_and(|d|d<=i.day && i.day-d<=90)
            && self.technology_known_by(x.owner(),CONTROL,i.day-1) && self.ledger.has_payment_batch(&id)
            && self.ledger.payment_minute(&pay)==Some(i.day*MINUTES_PER_DAY)
            && self.ledger.has_payment(&pay,&w.payer(),&worker.account_id,HOURS*w.hourly_wage,"wage",&x.station)
            && KIT.into_iter().zip(i.prices).all(|((g,_),price)|{
                let key=format!("{id}:{g}");
                price>0 && self.ledger.payment_minute(&key)==Some(i.day*MINUTES_PER_DAY)
                    && self.ledger.has_payment(&key,&w.payer(),&seller,price,"goods",g)
            })
    }
    pub(super) fn validate_signals(&self)->io::Result<()> {
        let b=&self.technology_v2.rail.signals;
        let now=self.clock.current_day();
        if b.crossings().any(|x|!self.valid_crossing(x) || x.traffic.shifted && b.boxes.get(&x.key()).is_none_or(|i|
                self.ledger.payment_minute(&x.approach.ticket()).is_none_or(|m|m/MINUTES_PER_DAY<=i.day)))
            || b.pending.iter().any(|(&id,x)|id!=x.approach.reservation || x.day().is_some())
            || b.first.iter().any(|(owner,x)|x.owner()!=owner || x.traffic.shifted || x.day().is_none())
            || b.latest.iter().any(|(k,x)|*k!=x.key() || x.traffic.shifted || x.day().is_none_or(|d|!self.control_record(x.owner(),d)))
            || b.signed.iter().any(|(k,&(d,n))|!(0..=now).contains(&d) || now-d>28 || !(1..=MAX_AMOUNT).contains(&n)
                || b.boxes.contains_key(k) || b.latest.get(k).is_none_or(|x|!self.technology_known_by(x.owner(),CONTROL,d)))
            || b.boxes.iter().any(|(k,i)|!self.valid_signal_box(k,i))
            || !self.valid_station_times()
            || b.used.iter().any(|(k,x)|*k!=x.key() || !x.traffic.shifted || x.day().is_none()) {
            return Err(invalid("会车原票、相邻工区或信号设备付款不符。"));
        }
        Ok(())
    }
    pub(super) fn signal_choices(&self,owner:&str,rows:&mut Vec<(String,String)>) {
        let b=&self.technology_v2.rail.signals;
        let now=self.clock.current_day();
        for (key,x) in &b.latest {
            if x.owner()!=owner || b.boxes.contains_key(key) {continue;}
            if let Some(&(d,n))=b.signed.get(key) {
                rows.push((format!("box:{key}:0"),format!("撤回集中调度 · {} · 第{}日截止 · 限{}",x.station,d+28,self.organization_currency(owner).amount(n))));
            } else if self.signal_site(x,now) && self.technology_known_by(owner,CONTROL,now)
                && self.public_works_authorized(owner,Some(&self.player)) {
                let w=&self.finance.works[&x.approach.edge];
                if let Some((_,n))=self.quote_rail_kit(w,KIT,HOURS) {
                    rows.push((format!("box:{key}:{n}"),format!("签集中调度 · {} · {} 接 {} · 对向会车等{}分 · 购两段信号设备、机械及铜，24工时 · 28日限{}",
                        x.station,x.approach.edge,x.opposing.edge,x.wait(),self.organization_currency(owner).amount(n))));
                } else {rows.push((String::new(),format!("集中调度 · {} · 信号设备材料不足",x.station)));}
            }
        }
    }
    pub(super) fn sign_signal(&mut self,key:&str)->io::Result<()> {
        let (pair,n)=key.split_once(':').ok_or_else(||invalid("缺信号改装价格。"))?;
        let orders=&mut self.technology_v2.rail.signals.signed;
        if n=="0" {orders.remove(pair);} else {
            orders.insert(pair.into(),(self.clock.current_day(),n.parse().map_err(|_|invalid("改装价格无效。"))?));
        }
        Ok(())
    }
    pub(super) fn signal_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        if !out.has(CONTROL) {return;}
        let b=&self.technology_v2.rail.signals;
        for (key,&(d,_)) in &b.signed {
            if let Some(x)=b.latest.get(key).filter(|x|x.owner()==owner) {out.signed(CONTROL,d,&x.station,"待改装两段信号");}
        }
        for i in b.boxes.values().filter(|i|i.source.owner()==owner) {
            out.installed(CONTROL,i.day,&i.source.station,format!("{} 接 {}",i.source.approach.edge,i.source.opposing.edge));
        }
        for x in b.used.values().filter(|x|x.owner()==owner && x.clear(&self.ledger)) {
            if let Some(d)=x.day() {out.used(CONTROL,d,format!("{} · 会车等候前移",x.station),x.wait(),"分钟");}
        }
    }
}
