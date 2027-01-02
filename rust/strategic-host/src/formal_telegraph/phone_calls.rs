//! One staffed circuit per pair. A booking buys no goods and cannot
//! deliver a quotation before the two current issues are actually out.
use super::*;
use crate::formal_bootstrap::council::WageTalk;

#[path="teleprinter.rs"]
mod printer;
#[path="radio_switch.rs"]
mod radio_switch;
#[path="phone_history.rs"]
mod history;
const LONG:&str="long_distance_telephony";
const CONNECT:i64=15;
#[derive(Clone,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
struct Party {org:String,actor:String,account:String}
#[derive(Clone,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
struct Meeting {
    edge:String,day:i64,who:[Party;2],from:usize,fee:[i64;2],
    good:String,lot:u64,destination:String,qty:i64,
    #[serde(default,skip_serializing_if="Option::is_none")]
    consult:Option<WageTalk>,
    #[serde(default)] print:bool,
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Session {meeting:Meeting,paid:BTreeMap<String,Shift>,result:Option<(i64,i64,bool)>}
#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Desk {
    consent:BTreeMap<String,Meeting>,
    current:BTreeMap<String,Session>,
    copies:BTreeMap<String,Session>,
    #[serde(skip_serializing_if="BTreeMap::is_empty")]
    voice:BTreeMap<String,Vec<Session>>,
    // A shipment can justify one reservation. Declines and interruption
    // consume the telephone opportunity, never the normal trade history.
    attempted:BTreeMap<u64,i64>,
    labor_booked:BTreeMap<u64,i64>,
}
impl Meeting {
    fn reference(&self)->String {
        if let Some(t)=&self.consult {
            return format!("{}|{}|{}|{}|{}|{}",t.topic,t.orders[0],t.orders[1],self.fee[0],self.fee[1],t.floor);
        }
        format!("{}{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",if self.print {"printed|"}else{""},self.edge,self.who[0].org,self.who[0].actor,
            self.who[1].org,self.who[1].actor,self.from,self.lot,self.destination,self.good,self.qty,self.fee[0],self.fee[1])
    }
    fn matches_talk(&self,t:&WageTalk)->bool {
        (0..2).all(|i|self.who[i].actor==t.agents[i] && self.who[i].org==t.orgs[i] && self.who[i].account==t.accounts[i])
    }
    fn batch(&self)->String {format!("trunk-call:{}:{}",self.edge,self.day)}
    fn ids(&self)->[String;2]{[0,1].map(|i|format!("{}:{i}",self.batch()))}
}
impl InitialWorld {
    fn merchant_party(&self,id:&str,center:&str,fee:i64,at_desk:bool)->Option<Party> {
        let o=self.organization(id)?;
        let terms=o.terms?;
        let p=self.merchant_operator(o)?;
        if p==id || self.market_center_at(&o.place)?.as_str()!=center || !self.org_can_manage_standing_route(id,p)
            || !self.enterprise_consent(id,p) || !self.personal_signature_available(p)
            || p!=self.player && self.org_can_manage_standing_route(id,&self.player) {return None;}
        let firm=o.firm.as_deref()?;
        let a=self.ledger.default_account(firm)?;
        let reserve=terms.hours.checked_mul(terms.wage_per_hour)?.checked_mul(terms.positions as i64)?.checked_mul(28)?;
        if self.wages.unpaid_for(a.account_id)>0 || a.available.checked_sub(reserve)?<fee {return None;}
        if at_desk {
            if self.character_action_busy(p) || !self.eligible_for_civil_work(p) {return None;}
            if let Some(start)=self.work.booking(p) {
                // A manager can answer at the counter during their own shift.
                let now=self.clock.snapshot().total_minutes;
                if self.work.merchant_manager(firm)!=Some(p) || start>now-now.rem_euclid(DAY)
                    || start+self.work.contract(&self.work_opening,p)?.hours*60<now {return None;}
            } else if self.work.has_contract(p) {return None;}
        }
        Some(Party{org:id.into(),actor:p.into(),account:a.account_id.into()})
    }

    fn switch_prices(&self,c:&Circuit,day:i64)->Option<[i64;2]> {
        let r=&c.route;
        if c.remaining()!=[0,0] || c.paid.last()?.day>=day || !self.phone_route_live(r,day)
            || c.paid.iter().any(|s|!r.clean(&self.ledger,s)) {return None;}
        let charge=|i:usize| self.phone_offer(&self.telegraph.phones.stations.get(&r.centers[i])?.site,Stage::Duty,day,false).map(|v|v.2);
        Some([charge(0)?,charge(1)?])
    }
    pub(in crate::formal_bootstrap) fn labor_call_missed(&self,n:u64)->bool {
        self.telegraph.phones.trunks.desk.labor_booked.get(&n).is_some_and(|&d|self.clock.snapshot().total_minutes>d*DAY+CONNECT)
    }
    pub(in crate::formal_bootstrap) fn union_switchboard(&self,center:&str)->Option<(String,[String;2],usize,i64)> {
        let day=self.clock.current_day();
        self.telegraph.phones.trunks.lines.values().find_map(|c|{
            let r=&c.route;
            let i=r.centers.iter().position(|a|a==center)?;
            if !self.technology_known_by(&r.gov,LONG,day){return None;}
            let price=self.switch_prices(c,day+1)?[i];
            Some((r.edge.clone(),r.centers.clone(),i,price))
        })
    }
    fn connected_clients(&self,c:&Circuit,day:i64)->Option<Meeting> {
        let r=&c.route;
        let fee=self.switch_prices(c,day)?;
        // A time-limited pair of member votes competes for the same circuit.
        if let Some(t)=self.authorized_talk(&r.edge,&r.centers,fee,day,false)
            .filter(|t|t.orders.iter().all(|n|!self.telegraph.phones.trunks.desk.labor_booked.contains_key(n))) {
            let who=[0,1].map(|i|Party{org:t.orgs[i].clone(),actor:t.agents[i].clone(),account:t.accounts[i].clone()});
            return Some(Meeting{edge:r.edge.clone(),day,who,fee,from:0,good:String::new(),lot:0,
                destination:String::new(),qty:0,consult:Some(t),print:false});
        }
        let signed=self.telegraph.phones.trunks.desk.consent.values().find(|m|m.day==day && m.edge==r.edge);
        if signed.is_none_or(|m|m.print) && self.dual_terminal(r,day,true) {
            let price=|i:usize|self.phone_offer(&self.telegraph.phones.stations[&r.centers[i]].site,Stage::PrintDuty,day,false).map(|v|v.2);
            if let (Some(x),Some(y))=(price(0),price(1)) {
                if let Some(m)=self.merchant_session(c,day,[x,y],true){return Some(m);}
            }
        }
        if signed.is_some_and(|m|m.print){return None;}
        self.merchant_session(c,day,fee,false)
    }
    fn merchant_session(&self,c:&Circuit,day:i64,fee:[i64;2],print:bool)->Option<Meeting> {
        let r=&c.route;
        let wait=if print {5} else {CONNECT};
        let shops=&self.organization_directory.merchants_by_station;
        for from in [0,1] {
            let to=1-from;
            let a=&r.centers[from];
            let b=&r.centers[to];
            if self.market_quote_delay_minutes(a,b).is_some_and(|v|v<=wait) {continue;}
            for id in shops.get(&r.nodes[from])? {
                let Some(caller)=self.merchant_party(id,a,fee[from],false) else {continue};
                let Some((lot,destination,good,qty))=self.phone_sale(id,a,b,|lot|
                    !self.telegraph.phones.trunks.desk.attempted.contains_key(&lot)) else {continue};
                for dest in shops.get(&r.nodes[to])? {
                    let Some(peer)=self.merchant_party(dest,b,fee[to],false) else {continue};
                    if caller.actor==peer.actor || caller.account==peer.account
                        || !self.organization(dest)?.goods.contains(&good)
                        || self.org_registry.allocation.stopped(dest,&format!("trade:{good}")) {continue;}
                    let who=if from==0 {[caller,peer]}else{[peer,caller]};
                    return Some(Meeting{edge:r.edge.clone(),day,who,fee,from,good,lot,destination,qty,consult:None,print});
                }
            }
        }
        None
    }
    pub(in crate::formal_bootstrap) fn long_phone_site(&self,gov:&str)->bool {
        self.telegraph.phones.trunks.lines.values().any(|c|c.route.gov==gov
            && self.connected_clients(c,self.clock.current_day()+1).is_some())
    }
    pub(in crate::formal_bootstrap) fn long_phone_record(&self,gov:&str,day:i64)->bool {
        self.telegraph.phones.trunks.lines.values().any(|c|c.route.gov==gov && c.remaining()==[0,0]
            && c.paid.last().is_some_and(|s|s.day<=day))
    }
    fn party_approves(&self,m:&Meeting,r:&Route)->bool {
        let desk=&self.telegraph.phones.trunks.desk;
        let manual=self.player_directs(&r.gov);
        (if manual {self.public_works_authorized(&r.gov,Some(&self.player)) && desk.consent.get(&r.gov)==Some(m)}
         else {self.phone_authority(&r.gov,None,m.day)})
            && m.who.iter().all(|p|p.actor!=self.player || desk.consent.get(&p.org)==Some(m))
    }
    pub(in crate::formal_bootstrap) fn call_choices(&self,owner:&str)->Vec<(String,String)> {
        let mut rows=self.printer_copies(owner);
        let day=self.clock.current_day();
        let lines=&self.telegraph.phones.trunks;
        if let Some(m)=lines.desk.consent.get(owner) {
            rows.push((format!("call:cancel:{}:{}",m.day,m.reference()),"撤销下一班通话授权".into()));
        }
        for s in lines.desk.current.values() {
            let m=&s.meeting;
            if m.who.iter().any(|p|p.org==owner && p.actor==self.player) {
                if let Some(t)=&m.consult {
                    let status=if s.result.is_some() {format!("已接通 · 互核班薪底线 {} 分，须另议",t.floor)}
                        else if self.clock.snapshot().total_minutes<m.day*DAY+m.wait() {"待接线".into()}else{"未接通，未付话费".into()};
                    rows.push((String::new(),format!("{} · 同业会谈 · {status}",m.edge)));
                    continue;
                }
                let msg=match s.result {Some((price,buy,ok))=>format!("两地互核 · 发地 {buy} 分 / 到地 {price} 分 · {}",if ok {"已按原条件登记常运"}else{"未达到常运条件"}),
                    None if self.clock.snapshot().total_minutes<m.day*DAY+m.wait()=>"待复核双方在岗与两端供电".into(),None=>"未接通，未收话费".into()};
                rows.push((String::new(),format!("{} · {} · {msg}",m.edge,m.good)));
            }
        }
        if !lines.desk.consent.contains_key(owner) {
            for c in lines.lines.values() {
                let r=&c.route;
                if !self.technology_known_by(&r.gov,LONG,day) {continue;}
                let Some(m)=self.connected_clients(c,day+1) else {continue};
                if let Some(label)=self.call_label(&m,r,owner) {
                    rows.push((format!("call:{}:{}",m.day,m.reference()),label));
                }
            }
        }
        rows
    }
    fn call_label(&self,m:&Meeting,r:&Route,owner:&str)->Option<String> {
        if owner==r.gov && self.player_directs(owner) && self.public_works_authorized(owner,Some(&self.player)) {
            return Some(format!("{} · {} · 明日两局值班上限 {} + {} 分，已出勤即付，未接通不收话费",m.edge,m.terms(),m.fee[0],m.fee[1]));
        }
        let i=m.who.iter().position(|p|p.org==owner && p.actor==self.player)?;
        if let Some(t)=&m.consult {
            return Some(format!("依决议 #{} 与 {} 预约明日同业磋商 · 接通由本会付 {} 分 · 不签工资合同",t.orders[i],m.who[1-i].org,m.fee[i]));
        }
        let action=if i==m.from {format!("符合原条件即登记常运 {} 毫单位至 {}，最低利润1分",m.qty,m.destination)}
            else {"只互报收市价，不签货约".into()};
        Some(format!("明日开市与 {} 互核 {} · {} · 接通付 {} 分 · {action}",m.who[1-i].org,m.good,m.terms(),m.fee[i]))
    }
    pub(in crate::formal_bootstrap) fn sign_call(&mut self,owner:&str,key:&str)->io::Result<()> {
        if !self.call_choices(owner).iter().any(|(k,_)|k==key) {return Err(invalid("通话当事人、线路或费用已变"));}
        if key.starts_with("call:cancel:") {self.telegraph.phones.trunks.desk.consent.remove(owner);return Ok(());}
        let day=self.clock.current_day()+1;
        let m=self.telegraph.phones.trunks.lines.values().find_map(|c| {
            let m=self.connected_clients(c,day)?;
            (format!("call:{day}:{}",m.reference())==key).then_some(m)
        }).ok_or_else(||invalid("无可预约的接线班"))?;
        self.telegraph.phones.trunks.desk.consent.insert(owner.into(),m);
        Ok(())
    }


    pub(in crate::formal_bootstrap) fn reserve_calls(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>) {
        self.close_subscriber_calls(day);
        let desk=&mut self.telegraph.phones.trunks.desk;
        for (edge,s) in std::mem::take(&mut desk.current) {
            if s.meeting.consult.is_none() && s.result.is_some(){desk.copies.insert(edge,s);}
        }
        desk.copies.retain(|_,s|day-s.meeting.day<=28);
        desk.labor_booked.retain(|_,d|day.saturating_sub(*d)<=30);
        desk.attempted.retain(|_,d|day.saturating_sub(*d)<=90);
        desk.consent.retain(|_,m|m.day==day);
        let mut busy=BTreeSet::new();
        for c in self.telegraph.phones.trunks.lines.values() {
            let r=&c.route;
            if !self.technology_known_by(&r.gov,LONG,day-1) {continue;}
            let Some(m)=self.connected_clients(c,day) else {continue};
            if !self.party_approves(&m,r) || m.who.iter().any(|p|busy.contains(&p.actor)) {continue;}
            let sites=r.centers.each_ref().map(|id|self.telegraph.phones.stations[id].site.clone());
            let h=m.stage().hours() as f64;
            if sites[0].pool==sites[1].pool || !sites.iter().all(|s| {
                let Some(i)=local.get_mut(&s.center) else {return false};
                self.phone_staff(&s.pool,day,2) && !self.yard_shifts().any(|p|p==&s.pool)
                    && !self.telegraph.phones.occupied.contains(&s.pool)
                    && self.administrative_market_book().is_some_and(|b|b.pool_markets.get(&s.pool)==Some(&s.center))
                    && !i.resources.combine_drivers.contains(&s.pool) && i.people*i.classes[0]>=2.
                    && i.hours.is_finite() && i.hours>=h && i.resources.civil_budget(s.district).is_some_and(|v|v.is_finite() && *v>=h)
            }) {continue;}
            for s in sites {
                let i=local.get_mut(&s.center).unwrap();
                *i.resources.civil_budget(s.district).unwrap()-=h;
                i.hours-=h;
                self.telegraph.phones.occupied.insert(s.pool.clone());
                self.telegraph.phones.reserved.push((s,m.stage()));
            }
            if let Some(t)=&m.consult {
                for n in t.orders {self.telegraph.phones.trunks.desk.labor_booked.insert(n,m.day);}
            } else {self.telegraph.phones.trunks.desk.attempted.insert(m.lot,m.day);}
            busy.extend(m.who.iter().map(|p|p.actor.clone()));
            self.telegraph.phones.trunks.desk.current.insert(r.edge.clone(),Session{meeting:m,paid:BTreeMap::new(),result:None});
        }
    }
    pub(in super::super) fn phone_duty(&self,s:&Site,day:i64)->Option<(String,i64)> {
        let book=&self.telegraph.phones.trunks;
        let node=self.macro_economy.local.get(&s.center)?;
        if self.macro_economy.markets().get(&node.unit)?.id!=s.market {return None;}
        book.current_duty(&s.center).and_then(|(r,m,i)|{
            (m.day==day && self.phone_route_live(r,day) && self.party_approves(m,r))
                .then(||(r.edge.clone(),m.fee[i]))
        })
    }
    pub(in crate::formal_bootstrap) fn next_phone_call(&self)->Option<i64> {
        let now=self.clock.snapshot().total_minutes;
        self.telegraph.phones.trunks.desk.current.values().map(|s|s.meeting.day*DAY+s.meeting.wait())
            .filter(|&at|at>now).min()
    }
    fn collect_connection(&mut self,m:&Meeting,treasury:&str,minute:i64,reference:&str)->io::Result<bool>{
        let batch=m.batch();
        let ids=m.ids();
        if self.ledger.room_for_receipt(treasury).unwrap_or(0)<m.fee[0]+m.fee[1]
            || self.ledger.retired_order(&batch) || self.ledger.has_payment_batch(&batch){return Ok(false);}
        let legs=[0,1].map(|i|PaymentLeg{id:&ids[i],from:&m.who[i].account,to:treasury,amount:m.fee[i],kind:"service_fee",reference});
        self.ledger.batch_payment(&batch,&legs,minute,&BTreeMap::new())?;
        Ok(true)
    }
    pub(in crate::formal_bootstrap) fn connect_calls(&mut self,minute:i64)->io::Result<()> {
        if !matches!(minute%DAY,5|CONNECT) {return Ok(());}
        let mut booked=std::mem::take(&mut self.telegraph.phones.trunks.desk.current);
        for (edge,s) in &mut booked {
            let m=&s.meeting;
            if s.result.is_some() || m.day*DAY+m.wait()!=minute || s.paid.len()!=2 {continue;}
            let c=&self.telegraph.phones.trunks.lines[edge];
            let r=&c.route;
            if m.print && !self.dual_terminal(r,m.day,true) || !self.party_approves(m,r) || !self.phone_route_live(r,m.day)
                || c.paid.iter().any(|w|!r.clean(&self.ledger,w)) || !self.technology_known_by(&r.gov,LONG,m.day-1)
                || !(0..2).all(|i| {
                    let p=&m.who[i];
                    let station=&self.telegraph.phones.stations[&r.centers[i]];
                    let batch=station.site.batch(m.day);
                    !self.ledger.disputed(&batch) && !self.ledger.disputed(&format!("{batch}:pay"))
                        && !self.ledger.disputed(&format!("{batch}:{POWER}"))
                        && (!m.print || !self.ledger.disputed(&format!("{batch}:paper")))
                        && (m.consult.is_some() || self.merchant_party(&p.org,&r.centers[i],m.fee[i],true).as_ref()==Some(p)
                        && !self.org_registry.allocation.stopped(&p.org,&format!("trade:{}",m.good))
                        && self.organization(&p.org).is_some_and(|o|o.goods.contains(&m.good)))
                }) {continue;}
            if let Some(t)=&m.consult {
                if self.authorized_talk(edge,&r.centers,m.fee,m.day,true).as_ref()!=Some(t)
                    || !m.matches_talk(t) {continue;}
                let treasury=format!("account:treasury:{}",r.gov);
                if !self.collect_connection(m,&treasury,minute,&m.reference())?{continue;}
                self.finish_talk(t,m.fee,m.day,&treasury)?;
                s.result=Some((t.floor,t.floor,false));
                continue;
            }
            let caller=&m.who[m.from];
            let [a,b]=[&r.centers[m.from],&r.centers[1-m.from]];
            if self.phone_sale(&caller.org,a,b,|lot|lot==m.lot)!=Some((m.lot,m.destination.clone(),m.good.clone(),m.qty)){continue;}
            let Some(q)=self.market_quote_snapshot(b,b,&m.good).copied() else {continue};
            let Some(own)=self.market_quote_snapshot(a,a,&m.good).copied() else {continue};
            if [q,own].iter().any(|v|v.observed_minute!=m.day*DAY || v.unit_centimes<=0)
                || self.market_quote_snapshot(a,b,&m.good).is_some_and(|old|old.observed_minute>=q.observed_minute){continue;}
            let treasury=format!("account:treasury:{}",r.gov);
            let reference=format!("{}|{}|{}|{}",m.reference(),q.observed_minute,q.unit_centimes,own.unit_centimes);
            if !self.collect_connection(m,&treasury,minute,&reference)?{continue;}
            let ordered=q.bid_funded && q.demand>0. && self.phone_review(&caller.org,&caller.actor,&m.destination,&m.good,m.qty);
            s.result=Some((q.unit_centimes,own.unit_centimes,ordered));
        }
        self.telegraph.phones.trunks.desk.current=booked;
        Ok(())
    }
}
impl Lines {
    fn current_duty(&self,center:&str)->Option<(&Route,&Meeting,usize)> {
        self.desk.current.iter().find_map(|(edge,s)|{
            let r=&self.lines.get(edge)?.route;
            Some((r,&s.meeting,r.centers.iter().position(|a|a==center)?))
        })
    }
    pub(in super::super) fn log_duty(&mut self,edge:&str,center:String,shift:Shift) {
        self.desk.current.get_mut(edge).unwrap().paid.insert(center,shift);
    }
}


impl InitialWorld {
    pub(in super::super) fn duty_receipts(&self)->impl Iterator<Item=String>+'_ {
        let desk=&self.telegraph.phones.trunks.desk;
        desk.current.values().chain(desk.copies.values()).chain(desk.voice.values().flatten()).flat_map(move |s|{
            s.paid.keys().map(move |a|format!("{}:pay",self.telegraph.phones.stations[a].site.batch(s.meeting.day)))
                .chain(s.result.map(|_|s.meeting.ids()[0].clone()))
        })
    }
    pub(in super::super) fn validate_duties(&self)->io::Result<()> {
        let now=self.clock.current_day();
        let net=&self.telegraph.phones;
        let desk=&net.trunks.desk;
        for id in self.technology.research.keys() {
            if self.research_committed_from(id,"teleprinters").is_some_and(|day|!self.long_phone_record(id,day)
                || !self.technology_known_by(id,LONG,day)){return Err(invalid("电传研究缺少通话业务基础"));}
            if self.research_committed_from(id,LONG).is_some_and(|day|!self.long_phone_record(id,day)) {
                return Err(invalid("远程电话研究早于两端敷设"));
            }
        }
        if desk.labor_booked.values().any(|&d|d>now || d<now-30) || desk.attempted.values().any(|&d|d>now || d<now-90) {return Err(invalid("电话预约日期不符"));}
        let valid=|m:&Meeting| net.trunks.lines.get(&m.edge).is_some_and(|c|
            c.remaining()==[0,0] && c.paid.last().is_some_and(|s|s.day<m.day)
            && self.technology_known_by(&c.route.gov,LONG,m.day-1)
            && (!m.print || m.consult.is_none() && self.dual_terminal(&c.route,m.day,false))
            && m.from<2 && m.consult.as_ref().map_or(m.qty>0 && m.lot>0,|t|m.matches_talk(t) && t.floor>0 && m.lot==0 && m.qty==0) && m.who[0].actor!=m.who[1].actor
            && m.who[0].account!=m.who[1].account && m.who[0].org!=m.who[1].org
            && m.who.iter().all(|p|!p.actor.is_empty() && !p.org.is_empty() && !p.account.is_empty())
            && m.fee.into_iter().all(|n|(1..=MAX_AMOUNT).contains(&n)));
        for (id,m) in &desk.consent {
            if !(now..=now+1).contains(&m.day) || !valid(m)
                || net.trunks.lines[&m.edge].route.gov!=*id && !m.who.iter().any(|p|p.org==*id)
                {return Err(invalid("电话授权对象或期限无效"));}
        }
        let mut busy=BTreeSet::new();
        for ((edge,s),archived) in desk.current.iter().map(|p|(p,false)).chain(desk.copies.iter().map(|p|(p,true))) {
            let m=&s.meeting;
            if !(0..=now).contains(&m.day) || (if archived {m.consult.is_some() || s.result.is_none() || !(1..=28).contains(&(now-m.day))}else{m.day!=now}) {
                return Err(invalid("电传存联日期或接通状态不符"));
            }
            let now=m.day;
            if m.consult.as_ref().is_some_and(|t|t.orders.iter().any(|n|desk.labor_booked.get(n)!=Some(&now)))
                || m.consult.is_none() && desk.attempted.get(&m.lot)!=Some(&now) || &m.edge!=edge || !valid(m) || m.who.iter().any(|p|!busy.insert((now,&p.actor))) {
                return Err(invalid("长途预约时段或双方不符"));
            }
            self.validate_call_receipts(&net.trunks.lines[edge].route,s)?;
        }
        self.validate_subscriber_calls(valid)
    }
    fn validate_call_receipts(&self,r:&Route,s:&Session)->io::Result<()> {
        let m=&s.meeting;
        let now=m.day;
        let treasury=format!("account:treasury:{}",r.gov);
        for (a,w) in &s.paid {
            let i=r.centers.iter().position(|v|v==a).ok_or_else(||invalid("接线端错置"))?;
            let site=&self.telegraph.phones.stations[a].site;
            let reference=format!("{}|{}",site.reference(m.stage()),m.reference());
            if w.permit.is_some() || w.day!=now || self.checked_phone_bill(site,w,m.stage(),&reference)
                .is_none_or(|cost|cost>m.fee[i] || m.fee[i]>cost+cost/4)
                {return Err(invalid("电话值班票据不符"));}
        }
        if let Some((sale,buy,_))=s.result {
            let reference=if m.consult.is_some(){m.reference()}else{format!("{}|{}|{sale}|{buy}",m.reference(),now*DAY)};
            if self.clock.snapshot().total_minutes<now*DAY+m.wait() || s.paid.len()!=2 || !self.ledger.has_payment_batch(&m.batch())
                || m.ids().iter().enumerate().any(|(i,id)|self.ledger.payment_minute(id)!=Some(now*DAY+m.wait())
                    || !self.ledger.has_payment(id,&m.who[i].account,&treasury,m.fee[i],"service_fee",&reference))
                {return Err(invalid("长途话费、时间或双方确认不符"));}
        } else if self.ledger.has_payment_batch(&m.batch()){return Err(invalid("已接通电话缺收据"));}
        Ok(())
    }
    pub(in super::super) fn duty_reference(&self,s:&Site)->Option<String> {
        let (_,m,_)=self.telegraph.phones.trunks.current_duty(&s.center)?;
        Some(format!("{}|{}",s.reference(m.stage()),m.reference()))
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn paid_exchange_duty(&self,owner:&str)->Option<i64> {
        let network=&self.telegraph.phones;
        network.trunks.desk.current.values().find_map(|s|{
            s.result?;
            let m=&s.meeting;
            let c=network.trunks.lines.get(&m.edge)?;
            let r=&c.route;
            if r.gov!=owner || m.print && !self.dual_terminal(r,m.day,true) || s.paid.len()!=2 || self.ledger.disputed(&m.batch())
                || m.ids().iter().any(|k|self.ledger.disputed(k))
                || !self.phone_route_live(r,m.day) || c.paid.iter().any(|p|!r.clean(&self.ledger,p))
                || r.centers.iter().any(|center|{
                    let batch=network.stations[center].site.batch(m.day);
                    self.ledger.disputed(&batch) || self.ledger.disputed(&format!("{batch}:pay"))
                        || self.ledger.disputed(&format!("{batch}:{POWER}")) || m.print && self.ledger.disputed(&format!("{batch}:paper"))
                }) {return None;}
            Some(m.day)
        })
    }
}
