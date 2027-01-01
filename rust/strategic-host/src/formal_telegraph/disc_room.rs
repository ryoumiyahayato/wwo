//! Independent tenants. A leased bench is not a completed amplifier or
//! a licence to the lessor's knowledge. A room has one use per day.
use super::*;
#[path="film_sound.rs"]mod sound;
const RECORD:&str="electrical_recording";
const FUND:&str="disc_room";
const RECEIVE:&str="disc_hall";

#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
enum Task { Signal, Playback, Console, Reader, Pair, Cut, Listen, DialoguePair, SyncFit, SyncWatch }
impl Task {
    // Game input lots. Two distinct supervised shifts, then at least
    // the two amplifier kits of an air studio. The lathe requires one
    // extra machinery kit. A master is charged as a 3 kg outsourced
    // blank (Science Museum Journal, Acoustic recording). The control
    // copy is sacrificed on first playback (BBC 1934 report 20, p. 5).
    fn lots(self)->&'static [(&'static str,i64)]{match self{
        Self::Signal=>&[("copper",1),("glass",1),("paper",1),(POWER,3)],
        Self::Playback=>&[("copper",1),("paper",1),(POWER,6)],
        Self::Console=>&[("copper",8),("glass",4),("machinery",6),("paper",1),(POWER,6)],
        Self::Reader=>&[("copper",8),("glass",4),("machinery",4),(POWER,6)],
        Self::Pair|Self::DialoguePair=>&[("industrial_chemicals",6),("paper",1),(POWER,6)],
        Self::SyncFit=>&[("machinery",4),("copper",8),("glass",4),(POWER,6)],
        Self::Cut|Self::Listen|Self::SyncWatch=>&[("paper",1),(POWER,6)],
    }}
    fn crew(self)->u64{if matches!(self,Self::Console|Self::Reader|Self::SyncFit){3}else{2}}
    fn hours(self)->i64{self.crew() as i64*8}
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Bill{
    task:Task,day:i64,rate:i64,prices:Vec<i64>,
    #[serde(default,skip_serializing_if="Option::is_none")] ticket:Option<u64>,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Room{
    station:Site,writer:bool,bills:Vec<Bill>,
}
#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Rooms{
    tenants:BTreeMap<String,Room>,
    grants:BTreeMap<String,(String,String,i64)>,
    #[serde(skip)] plan:Vec<(String,Site,Task,bool)>,
}
impl Rooms{
    pub(super) fn empty(&self)->bool{self.tenants.is_empty() && self.grants.is_empty()}
    pub(super) fn posts(&self)->impl Iterator<Item=&String>{
        self.plan.iter().flat_map(|(_,s,t,_)|std::iter::repeat(&s.pool).take(t.crew() as usize))
    }
}
fn batch(id:&str,s:&Site,day:i64)->String{format!("disc-room:{id}:{}:{}:{day}",s.owner,s.center)}
fn description(s:&Site,t:Task,writer:bool,ticket:Option<u64>)->String{
    let suffix=ticket.map(|n|format!(":{n}")).unwrap_or_default();
    format!("record:{t:?}:{}:{}:{}:{}:{}{suffix}",s.district.index(),s.pool,s.market,s.center,u8::from(writer))
}
fn clean(w:&InitialWorld,id:&str,s:&Site,b:&Bill)->bool{
    let key=batch(id,s,b.day);
    ["pay","rent"].into_iter().chain(b.task.lots().iter().map(|(g,_)|*g))
        .all(|k|!w.ledger.disputed(&format!("{key}:{k}")))
}
impl Room{
    fn next(&self)->Task{
        match self.bills.len(){0=>Task::Signal,1=>Task::Playback,2=>if self.writer{Task::Console}else{Task::Reader},
            3 if self.writer=>Task::Pair,_=>if self.writer{Task::Cut}else{Task::Listen}}
    }
}
impl InitialWorld{
    fn disc_price(&self,s:&Site,t:Task,day:i64,live:bool)->Option<(i64,Vec<i64>,i64)>{
        let node=self.macro_economy.local.get(&s.center)?;
        let rate=node.paid_sector_work(day*DAY)[1].0.filter(|n|(1..=1_000_000).contains(n))?;
        // One local skilled hour rents the room, as for a screening.
        let mut total=rate*(t.hours()+1);
        let mut prices=vec![];
        for &(g,q) in t.lots(){
            let price=if !live && g==POWER{
                (node.goods.get(g)?.price_centimes.checked_mul(q)?.checked_add(999)?/1000).max(1)
            }else{
                if g==POWER && self.macro_economy.public_kwh(&s.center)<q{return None;}
                self.macro_economy.construction_input_quote(&node.unit,&s.center,g,q).ok()?
            };
            total=total.checked_add(price).filter(|n|price>0 && *n<=MAX_AMOUNT)?;
            prices.push(price);
        }
        Some((rate,prices,total))
    }
    fn buy_disc_shift(&mut self,id:&str,s:&Site,t:Task,writer:bool,day:i64,cap:i64)->io::Result<Option<Bill>>{
        let Some((rate,prices,total))=self.disc_price(s,t,day,true) else{return Ok(None)};
        if total>cap{return Ok(None);}
        let Some(payer)=self.organization_fund(id).map(|a|a.account_id.to_owned()) else{return Ok(None)};
        let landlord=self.ledger.treasury_account(&s.owner)?;
        let worker=self.ledger.opening_class_account(&s.center,0)?;
        let seller=Ledger::market_account_id(&s.market);
        let key=batch(id,s,day);
        let unit=self.macro_economy.local[&s.center].unit.clone();
        let wage=rate*t.hours();
        if self.ledger.has_payment_batch(&key) || self.ledger.retired_order(&key)
            || self.ledger.room_for_receipt(&worker).unwrap_or(0)<wage
            || self.ledger.room_for_receipt(&landlord).unwrap_or(0)<rate
            || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<total-wage-rate
            || self.macro_economy.local[&s.center].receipts_due>MAX_AMOUNT-(total-wage-rate){return Ok(None);}
        let ticket=if t==Task::Listen{let Some(n)=self.disc_delivery_due(id,day) else{return Ok(None)};Some(n)}
            else if t==Task::SyncWatch{let Some(n)=self.dialogue_ticket_due(id,day) else{return Ok(None)};Some(n)}else{None};
        let reference=description(s,t,writer,ticket);
        let pay=format!("{key}:pay");
        let rent=format!("{key}:rent");
        let ids=t.lots().iter().map(|(g,_)|format!("{key}:{g}")).collect::<Vec<_>>();
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&unit,&s.center,t.lots(),|invoice|{
            if invoice!=prices.as_slice(){return Err(invalid("录放室物料变价"));}
            let mut legs=vec![PaymentLeg{id:&pay,from:&payer,to:&worker,amount:wage,kind:"wage",reference:&reference},
                PaymentLeg{id:&rent,from:&payer,to:&landlord,amount:rate,kind:"lease_rent",reference:&s.center}];
            for (((g,_),n),&amount) in t.lots().iter().zip(&ids).zip(invoice){
                legs.push(PaymentLeg{id:n,from:&payer,to:&seller,amount,kind:"goods",reference:g});
            }
            ledger.with_market_seller(&s.market,|l|l.batch_payment(&key,&legs,day*DAY,&BTreeMap::new()))
        })?;
        Ok(Some(Bill{task:t,day,rate,prices,ticket}))
    }
}

type Applicants=BTreeMap<(String,bool),String>;
fn line(writer:bool)->&'static str{if writer{FUND}else{RECEIVE}}
impl InitialWorld{
    fn disc_sites(&self,day:i64)->Applicants{
        if self.telegraph.phones.stations.is_empty() || crate::calendar::date_at_day(day).0<1925{return Applicants::new();}
        let mut applicants=self.disc_candidates(self.clock.snapshot().total_minutes.max(self.transport.migration_clock()));
        applicants.retain(|(id,writer),center|{
            let Some(r)=self.telegraph.phones.stations.get(center) else{return false};
            self.studio_base(r,day) && self.phone_staff(&r.site.pool,day,3)
                && self.telegraph.phones.discs.tenants.get(id).is_none_or(|old|old.writer==*writer && old.station==r.site)
        });
        applicants
    }
    fn disc_pair(&self,sites:&Applicants,id:&str,writer:bool,authorized:bool)->Option<Site>{
        let center=sites.get(&(id.into(),writer))?;
        sites.iter().any(|((other,w),place)|other!=id && *w!=writer && place!=center
            && (!authorized || self.approved_member_target(other,line(*w)).is_some())
            && (if writer{self.potential_disc_route(id,other)}else{self.potential_disc_route(other,id)})
            && self.organization_fund(other).zip(self.organization_fund(id)).is_some_and(|(a,b)|a.denomination==b.denomination))
            .then(||self.telegraph.phones.stations[center].site.clone())
    }
    pub(in crate::formal_bootstrap) fn disc_bid(&self,id:&str)->Option<(&'static str,i64)>{
        let day=self.clock.current_day()+1;
        if self.telegraph.phones.discs.tenants.contains_key(id) || !self.organization(id)?.kind.is_civic(){return None;}
        let sites=self.disc_sites(day);
        let writer=sites.contains_key(&(id.into(),true));
        let s=if writer{self.telegraph.phones.stations.get(sites.get(&(id.into(),true))?)?.site.clone()}
            else{self.disc_pair(&sites,id,false,false)?};
        let steps=[Task::Signal,Task::Playback,if writer{Task::Console}else{Task::Reader},if writer{Task::Pair}else{Task::Listen}];
        let cost=steps.into_iter().map(|t|self.disc_price(&s,t,day,false).map(|q|q.2)).collect::<Option<Vec<_>>>()?.into_iter().max()?;
        Some((line(writer),cost))
    }
    fn disc_cap(&self,id:&str,writer:bool,s:&Site)->Option<i64>{
        let (_,market,net)=self.civic_research_surplus(id)?;
        if market!=s.market{return None;}
        Some(self.approved_member_target(id,line(writer))?.limit(net))
    }
    pub(super) fn lease_menu(&self,gov:&str)->Vec<(String,String,String)>{
        let mut rows=vec![];
        if !self.player_directs(gov) || !self.public_works_authorized(gov,Some(&self.player)){return rows;}
        let day=self.clock.current_day();
        for (id,(center,actor,signed)) in &self.telegraph.phones.discs.grants{
            if self.telegraph.phones.stations.get(center).is_some_and(|r|r.site.owner==gov){
                rows.push((format!("disc-stop:{id}:{center}:{actor}:{signed}"),format!("停止出租 · {center} · {id}"),id.clone()));
            }
        }
        for ((id,w),center) in self.disc_sites(day+1){
            if self.telegraph.phones.stations[&center].site.owner==gov && self.approved_member_target(&id,line(w)).is_some()
                && !self.telegraph.phones.discs.grants.contains_key(&id){
                rows.push((format!("disc-let:{id}:{center}:{day}"),format!("{center} · 向 {id} 出租电话局余班28日，按班收当地一小时工资，工料租方另付"),id));
            }
        }
        rows
    }
    pub(super) fn sign_lease(&mut self,gov:&str,key:&str)->io::Result<()>{
        let (_,_,id)=self.lease_menu(gov).into_iter().find(|r|r.0==key).ok_or_else(||invalid("出租委托已变"))?;
        if key.starts_with("disc-stop:"){self.telegraph.phones.discs.grants.remove(&id);}
        else{
            let center=self.disc_sites(self.clock.current_day()+1).into_iter()
                .find_map(|((owner,_),center)|(owner==id && key==format!("disc-let:{id}:{center}:{}",self.clock.current_day())).then_some(center))
                .ok_or_else(||invalid("场所已变"))?;
            self.telegraph.phones.discs.grants.insert(id,(center,self.player.clone(),self.clock.current_day()));
        }
        Ok(())
    }
    fn lessor_agrees(&self,id:&str,s:&Site,day:i64)->bool{
        if !self.player_directs(&s.owner){return self.phone_authority(&s.owner,None,day);}
        self.telegraph.phones.discs.grants.get(id).is_some_and(|(center,actor,d)|
            center==&s.center && *d<day && day-*d<=28 && actor==&self.player
            && self.public_works_authorized(&s.owner,Some(actor)))
    }
    pub(in crate::formal_bootstrap) fn recording_subject(&self,id:&str)->Option<&'static str>{
        let day=self.clock.current_day();
        self.approved_member_target(id,FUND)?;
        let sites=self.disc_sites(day+1);
        let s=self.telegraph.phones.stations.get(sites.get(&(id.into(),true))?)?.site.clone();
        if !self.lessor_agrees(id,&s,day+1){return None;}
        if !self.technology_known_by(id,TECH,day){return Some(TECH);}
        let room=self.telegraph.phones.discs.tenants.get(id)?;
        (room.writer && room.station==s && self.disc_ready(id,true,day)
            && room.bills.iter().take(4).all(|b|clean(self,id,&s,b))
            && self.disc_cap(id,true,&s)? >= self.disc_price(&s,Task::Pair,day+1,false)?.2).then_some(RECORD)
    }
    pub(in crate::formal_bootstrap) fn disc_ready(&self,id:&str,writer:bool,day:i64)->bool{
        self.telegraph.phones.discs.tenants.get(id).is_some_and(|r|r.writer==writer && r.bills.len()>=3
            && r.bills.iter().take(3).all(|b|b.day<=day && clean(self,id,&r.station,b)))
    }
}

impl InitialWorld{
    pub(super) fn reserve_discs(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>){
        let n=&mut self.telegraph.phones.discs;
        n.plan.clear();
        n.grants.retain(|_,(_,_,d)|day-*d<=28);
        let sites=self.disc_sites(day);
        // A previously installed cinema tenant needs no fresh job advert.
        let mut pending=BTreeMap::new();
        for (id,r) in &self.telegraph.phones.discs.tenants {
            if !self.telegraph.phones.stations.get(&r.station.center).is_some_and(|station|station.site==r.station && self.studio_base(station,day)){continue;}
            if let Some(t)=self.sound_task(id,r,day){
                pending.insert((id.clone(),r.writer),(r.station.clone(),t));
            }
        }
        let applicants=pending.keys().chain(sites.keys().filter(|k|!pending.contains_key(*k)));
        for (id,writer) in applicants{
            let sound=pending.get(&(id.clone(),*writer));
            // Local commissioning ends at the console. Actual production
            // of the two blanks still requires the receiving room and route.
            let commissioning=*writer && self.telegraph.phones.discs.tenants.get(id).is_none_or(|r|r.bills.len()<3);
            let Some(s)=sound.map(|(s,_)|s.clone()).or_else(||{
                if commissioning{
                    let center=sites.get(&(id.clone(),true))?;
                    Some(self.telegraph.phones.stations.get(center)?.site.clone())
                }else{self.disc_pair(&sites,id,*writer,true)}
            }) else{continue};
            let n=&self.telegraph.phones;
            if n.discs.plan.iter().any(|(other,_,_,_)|other==id) || n.occupied.contains(&s.pool)
                || n.permits.contains_key(&s.owner) || self.yard_shifts().any(|p|p==&s.pool)
                || !self.lessor_agrees(id,&s,day) || !self.local_utility_shift(&s.center,day-1)
                || *writer && !self.technology_known_by(id,TECH,day-1){continue;}
            let room=n.discs.tenants.get(id);
            if room.is_some_and(|r|r.bills.last().is_none_or(|b|b.day>=day) || r.bills.iter().any(|b|!clean(self,id,&s,b))){continue;}
            let t=sound.map(|(_,t)|*t).unwrap_or_else(||room.map_or(Task::Signal,Room::next));
            if t==Task::Pair && (!self.live_disc_source(id,day*DAY) || room.is_some_and(|r|r.bills.len()>3) || !sites.iter().any(|((buyer,w),place)|
                    !*w && place!=&s.center && self.potential_disc_route(id,buyer) && self.disc_ready(buyer,false,day-1) && self.approved_member_target(buyer,RECEIVE).is_some()))
                || t==Task::Listen && self.disc_delivery_due(id,day).is_none()
                || t==Task::Cut && !self.disc_speech_due(id,day){continue;}
            let Some((_,_,cost))=self.disc_price(&s,t,day,false) else{continue};
            if (if t.voice(){self.voice_allowance(id)}else{self.disc_cap(id,*writer,&s)}).is_none_or(|cap|cap<cost){continue;}
            let Some(i)=local.get_mut(&s.center) else{continue};
            let h=t.hours() as f64;
            if i.resources.combine_drivers.contains(&s.pool) || !(i.people*i.classes[0]>=t.crew() as f64)
                || !i.hours.is_finite() || i.hours<h{continue;}
            let Some(hours)=i.resources.district_budget(s.district).filter(|a|a.is_finite() && **a>=h) else{continue};
            *hours-=h;i.hours-=h;
            self.telegraph.phones.occupied.insert(s.pool.clone());
            self.telegraph.phones.discs.plan.push((id.clone(),s,t,*writer));
        }
    }
    pub(super) fn settle_disc_rooms(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()>{
        for (id,s,t,writer) in std::mem::take(&mut self.telegraph.phones.discs.plan){
            let i=local.get_mut(&s.center).ok_or_else(||invalid("录放室市场缺失"))?;
            let h=t.hours() as f64;
            let hours=i.resources.district_budget(s.district).ok_or_else(||invalid("录放室工时缺失"))?;
            *hours+=h;i.hours+=h;
            self.telegraph.phones.occupied.remove(&s.pool);
            if !self.local_utility_shift(&s.center,day) || !self.lessor_agrees(&id,&s,day)
                || !self.phone_staff(&s.pool,day,t.crew()){continue;}
            let Some(cap)=(if t.voice(){self.voice_allowance(&id)}else{self.disc_cap(&id,writer,&s)}) else{continue};
            let Some(b)=self.buy_disc_shift(&id,&s,t,writer,day,cap)? else{continue};
            *hours-=h;i.hours-=h;
            self.telegraph.phones.occupied.insert(s.pool.clone());
            self.telegraph.phones.discs.tenants.entry(id).or_insert_with(||Room{station:s,writer,bills:vec![]}).bills.push(b);
        }
        Ok(())
    }
    pub(super) fn disc_receipts(&self)->impl Iterator<Item=String>+'_{
        self.telegraph.phones.discs.tenants.iter().flat_map(|(id,r)|r.bills.iter().map(move |b|format!("{}:pay",batch(id,&r.station,b.day))))
    }
    pub(super) fn validate_discs(&self)->io::Result<()>{
        let bad=||invalid("录放室实训、租约、装机或唱片工料账不符");
        let now=self.clock.current_day();
        let n=&self.telegraph.phones;
        for (center,actor,d) in n.discs.grants.values(){
            if !(0..=now).contains(d) || now-*d>28 || self.person(actor).is_none() || !n.stations.contains_key(center){return Err(bad());}
        }
        let mut occupied=BTreeSet::new();
        let mut tickets=BTreeSet::new();
        for (id,r) in &n.discs.tenants{
            let s=&r.station;
            let station=n.stations.get(&s.center).ok_or_else(bad)?;
            if s!=&station.site || station.work.len()!=ORDER.len() || r.bills.is_empty(){return Err(bad());}
            let mut last=station.work.last().ok_or_else(bad)?.day;
            let payer=self.organization_fund(id).ok_or_else(bad)?.account_id;
            let rent=format!("account:treasury:{}",s.owner);
            let worker=self.ledger.opening_class_account(&s.center,0)?;
            let seller=Ledger::market_account_id(&s.market);
            for (i,b) in r.bills.iter().enumerate(){
                let required=match i{0=>Task::Signal,1=>Task::Playback,2=>if r.writer{Task::Console}else{Task::Reader},
                    3 if r.writer=>Task::Pair,_=>if r.writer{Task::Cut}else{Task::Listen}};
                let k=batch(id,s,b.day);
                let pay=format!("{k}:pay");
                if b.day<=last || b.day>now || (required!=b.task && !self.voice_bill_ok(id,r,i,b)) || !(1..=1_000_000).contains(&b.rate)
                    || matches!(b.task,Task::Listen|Task::SyncWatch)!=b.ticket.is_some()
                    || b.ticket.is_some_and(|ticket|!tickets.insert(ticket) || !(if b.task==Task::SyncWatch{
                        self.dialogue_origin(id,ticket,b.day)
                    }else{self.disc_bill_origin(id,ticket,b.day)}))
                    || !occupied.insert((&s.pool,b.day)) || r.writer && !self.held_before_retirement(id,TECH,b.day-1)
                    || !self.ledger.has_payment_batch(&k) || self.ledger.payment_minute(&pay)!=Some(b.day*DAY)
                    || !self.ledger.has_payment(&pay,payer,&worker,b.rate*b.task.hours(),"wage",&description(s,b.task,r.writer,b.ticket))
                    || !self.ledger.has_payment(&format!("{k}:rent"),payer,&rent,b.rate,"lease_rent",&s.center)
                    || b.prices.len()!=b.task.lots().len() || b.prices.iter().zip(b.task.lots()).any(|(&v,(g,_))|
                        v<=0 || !self.ledger.has_payment(&format!("{k}:{g}"),payer,&seller,v,"goods",g)){return Err(bad());}
                last=b.day;
            }
        }
        Ok(())
    }
}

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn disc_watch(&self,id:&str,writer:bool,day:i64,live:bool)->Option<&str>{
        let r=self.telegraph.phones.discs.tenants.get(id)?;
        let b=r.bills.iter().rev().take_while(|b|b.day>=day).find(|b|b.day==day)?;
        if r.writer!=writer || b.task!=(if writer{Task::Cut}else{Task::Listen}) || live &&
            (self.disc_cap(id,writer,&r.station).is_none() || !clean(self,id,&r.station,b) || !self.disc_ready(id,writer,day)
             || writer && !clean(self,id,&r.station,&r.bills[3])) {return None;}
        Some(&r.station.center)
    }
    pub(in crate::formal_bootstrap) fn disc_pair_day(&self,id:&str)->Option<i64>{
        let r=self.telegraph.phones.discs.tenants.get(id)?;
        r.bills.get(3).filter(|b|b.task==Task::Pair).map(|b|b.day)
    }
    pub(in crate::formal_bootstrap) fn disc_route_allowance(&self,id:&str)->Option<i64>{
        let r=self.telegraph.phones.discs.tenants.get(id)?;
        self.disc_cap(id,true,&r.station)
    }
}

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn disc_writers(&self,day:i64)->Vec<String>{
        self.telegraph.phones.discs.tenants.iter().filter(|(_,r)|r.writer
            && r.bills.last().is_some_and(|b|b.day==day && b.task==Task::Cut)).map(|(id,_)|id.clone()).collect()
    }
    pub(in crate::formal_bootstrap) fn disc_room_line(&self,id:&str)->Option<String>{
        let r=self.telegraph.phones.discs.tenants.get(id)?;
        Some(format!("{} · {} · 实训 {}/2 班 · {} · 付费班共 {} · 当期岗位失效后不排听讲，已付班费和陆运不退",r.station.center,
            if r.writer{"电气刻录室"}else{"阅览室放盘台"},r.bills.len().min(2),
            if r.bills.len()<3{"待装机"}else if r.writer && r.bills.len()>=4{"双坯已付"}else{"已装机"},r.bills.len()))
    }
}

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn disc_ready_on(&self,id:&str,day:i64)->bool{
        self.telegraph.phones.discs.tenants.get(id).is_some_and(|r|!r.writer
            && r.bills.get(2).is_some_and(|b|b.day<=day && b.task==Task::Reader))
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn disc_watch_day(&self,host:&str,ticket:u64)->Option<i64>{
        self.telegraph.phones.discs.tenants.get(host)?.bills.iter().find(|b|b.ticket==Some(ticket)).map(|b|b.day)
    }
}
