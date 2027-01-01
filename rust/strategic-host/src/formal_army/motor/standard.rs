// One approved running-gear pattern per government. Only a paid workshop
// order fits the seats and makes one boxed replacement. The box is separate
// from the vehicle, including after a subsequent loss or conversion.
use super::*;

const TOPIC:&str="armoured_vehicle_standards";
const BOX_KG:u32=60;
const LOAD_HOURS:i64=2;
const PREFIX:&str="motor:chassis:parts:";

#[derive(Serialize,Deserialize,Clone,Debug,PartialEq,Eq)]
pub(in crate::formal_bootstrap::army::motor::chassis) enum Fitting { Equip, Replenish, Install(u64) }
impl Fitting {
    pub(in crate::formal_bootstrap::army::motor::chassis) fn label(&self)->String{
        match self {
            Self::Equip=>"统一履带轴座并另制60千克修理包，增钢120千克与18工时".into(),
            Self::Replenish=>"同规格补制一包，另用钢60千克与4工时".into(),
            Self::Install(id)=>format!("卸装到站修理包 #{id}，抵钢60千克，免8工时配制，另用2工时卸车"),
        }
    }
    pub(in crate::formal_bootstrap::army::motor::chassis) fn hours(&self)->i64{
        match self{Self::Equip=>18,Self::Replenish=>4,Self::Install(_)=>LOAD_HOURS-8}
    }
    pub(in crate::formal_bootstrap::army::motor::chassis) fn steel(&self)->i64{
        match self{Self::Equip=>120,Self::Replenish=>i64::from(BOX_KG),Self::Install(_)=>-i64::from(BOX_KG)}
    }
}

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(in crate::formal_bootstrap::army::motor::chassis) struct Parts {
    orders:BTreeMap<String,Transfer>,
    trips:BTreeMap<u64,Shipment>,
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Transfer {
    owner:String,from:String,to:String,source:u32,recipient:u32,day:i64,edge:String,rate:i64,fare:i64,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Shipment {t:Transfer,arrival:i64,received:Option<i64>}

impl Transfer {
    fn key(&self)->String{format!("{PREFIX}{self:?}")}
    fn batch(&self)->String{format!("armour-spare:{}:{}:{}",self.owner,self.from,self.source)}
    fn total(&self)->Option<i64>{
        if self.fare<=0 || self.rate<=0{return None;}
        self.rate.checked_mul(LOAD_HOURS)?.checked_add(self.fare).filter(|&n|n<=MAX_AMOUNT)
    }
    fn bills(&self,id:u64,worker:String)->[(String,String,i64,&'static str,String);2]{
        let b=self.batch();
        [(format!("{b}:haul"),TRANSPORT_ACCOUNT.into(),self.fare,"freight",format!("transport:{id}")),
         (format!("{b}:load"),worker,self.rate*LOAD_HOURS,"wage",self.key())]
    }
    fn uncontested(&self,w:&InitialWorld)->bool{
        let b=self.batch();
        let clear=[&b,&format!("{b}:haul"),&format!("{b}:load")].into_iter().all(|k|!w.ledger.disputed(k));
        clear
    }
}
impl Parts{
    pub(in crate::formal_bootstrap::army::motor::chassis) fn empty(&self)->bool{self.orders.is_empty() && self.trips.is_empty()}
    pub(in crate::formal_bootstrap::army::motor::chassis) fn receipts(&self)->impl Iterator<Item=String>+'_{
        self.trips.values().map(|r|r.t.batch())
    }
}
impl Order {
    pub(in crate::formal_bootstrap::army::motor::chassis) fn fitting(&self)->Option<&Fitting>{
        self.kit.as_ref()?.target.fitting.as_ref()
    }
    fn series(&self)->Option<TankModel>{Some(self.kit.as_ref()?.target.model)}
}
impl Vehicle {
    fn approved(&self,before:i64)->Option<&Order>{
        self.jobs.iter().rev().filter(|j|i64::from(j.day)<before)
            .take_while(|j|j.kit.as_ref().is_some_and(|k|k.target.service()))
            .find(|j|j.fitting()==Some(&Fitting::Equip))
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn armour_parts_record(&self,o:&str,day:i64)->bool{
        let mut universal=BTreeSet::new();
        let mut other=BTreeSet::new();
        for (slot,v) in &self.armies.motors.chassis.tanks{
            if v.proven_model(o,TankModel::Universal,day){universal.insert(slot);}
            if [TankModel::Medium,TankModel::Destroyer,TankModel::Howitzer].into_iter().any(|m|v.proven_model(o,m,day)){other.insert(slot);}
            if !universal.is_empty() && !other.is_empty() && universal.union(&other).count()>=2{return true;}
        }
        false
    }
    fn at_parts_shop(&self,v:&Vehicle,o:&str)->bool{
        let Some(job)=v.jobs.last() else{return false;};
        if job.owner!=o || !v.model().medium_family() || v.wreck().is_some() || !self.medium_released(v)
            || !self.tank_paid(v) || !self.vehicle_at_rail(v,true) || !self.rail_near(job,&job.center)
            || !self.tank_crew(v.crew(),o) || self.armies.engaged(v.crew()) {return false;}
        self.rail_yard(&job.center,o).is_some_and(|d|self.chassis_unit(v.crew(),d,o))
            && self.uncontested_chassis(&self.armies.motors.chassis.deliveries[&job.slot()])
    }
    fn parts_partner(&self,v:&Vehicle,o:&str,at:i64)->bool{
        let Some(job)=v.jobs.last() else{return false;};
        self.armies.motors.chassis.tanks.values().any(|w|{
            let Some(other)=w.jobs.last() else{return false;};
            job.center!=other.center && v.model()!=w.model() && self.at_parts_shop(w,o)
                && self.rail_link(&job.center,&other.center,at,BOX_KG).is_some()
        })
    }
    pub(in crate::formal_bootstrap) fn armour_parts_site(&self,o:&str)->bool{
        let day=self.clock.current_day();
        self.technology_known_by(o,"universal_tanks",day)
            && self.technology_known_by(o,"interchangeable_parts_standards",day)
            && self.armour_parts_record(o,day)
            && self.armies.motors.chassis.tanks.values().any(|v|v.available()<LIMIT
                && self.at_parts_shop(v,o) && self.parts_partner(v,o,self.transport.migration_clock()))
    }
    fn part_used(&self,id:u64)->bool{
        self.armies.motors.chassis.paid().any(|o|o.fitting()==Some(&Fitting::Install(id)))
    }
    pub(in crate::formal_bootstrap::army::motor::chassis) fn fitting_quote(&self,o:&Order,k:&Kit,day:u32)->Option<Fitting>{
        let t=i64::from(day);
        if !k.target.service() || !k.target.model.medium_family() || !self.technology_known_by(&o.owner,TOPIC,t-1){return None;}
        let w=&self.armies.motors.chassis;
        let v=w.tanks.get(&o.slot())?;
        if !self.at_parts_shop(v,&o.owner){return None;}
        if v.approved(t).is_none(){
            return self.parts_partner(v,&o.owner,(t*MINUTES_PER_DAY).max(self.transport.migration_clock())).then_some(Fitting::Equip);
        }
        let incoming=w.parts.trips.iter().find_map(|(&id,r)|{
            let b=&r.t;
            if b.owner!=o.owner || b.to!=o.center || !r.received.is_some_and(|m|m<=t*MINUTES_PER_DAY)
                || !b.uncontested(self) || self.part_used(id){return None;}
            let source=w.tanks.get(&depot(&b.owner,&b.from))?.jobs.iter().find(|j|j.day==b.source)?;
            (source.series()!=Some(v.model()) && self.uncontested_chassis(source)).then_some(Fitting::Install(id))
        });
        if incoming.is_some(){return incoming;}
        if self.stocked_box(v,t).is_some(){return None;}
        w.tanks.values().any(|other|other.model()!=v.model() && other.available()<=2
            && other.approved(t).is_some() && self.at_parts_shop(other,&o.owner)
            && other.jobs.last().is_some_and(|j|!self.pending_box(j)
                && self.rail_link(&o.center,&j.center,(t*MINUTES_PER_DAY).max(self.transport.migration_clock()),BOX_KG).is_some()))
            .then_some(Fitting::Replenish)
    }
}

impl Order{
    fn makes_box(&self)->bool {matches!(self.fitting(),Some(Fitting::Equip|Fitting::Replenish))}
}
impl InitialWorld {
    fn stocked_box<'a>(&self,v:&'a Vehicle,t:i64)->Option<&'a Order>{
        let parts=&self.armies.motors.chassis.parts;
        v.jobs.iter().find(|j|i64::from(j.day)<t && j.makes_box() && j.series()==Some(v.model())
            && !parts.trips.values().any(|r|r.t.source==j.day && r.t.from==j.center && r.t.owner==j.owner))
    }
    fn pending_box(&self,j:&Order)->bool {
        self.armies.motors.chassis.parts.trips.iter().any(|(&id,r)|r.t.to==j.center && r.t.owner==j.owner
            && !self.part_used(id) && r.t.uncontested(self)
            && self.armies.motors.chassis.tanks.get(&depot(&j.owner,&r.t.from)).is_some_and(|v|
                v.jobs.iter().any(|s|s.day==r.t.source && s.series()!=j.series() && self.uncontested_chassis(s))))
    }
    fn parts_need(&self,o:&Order,input:&LocalInputs)->bool{
        let Some(node)=self.macro_economy.local.get(&o.center) else{return false;};
        let Some(model)=o.series() else{return false;};
        let available=|n|self.macro_economy.construction_input_quote(&node.unit,&o.center,"steel",n).is_ok();
        let steel=model.steel(true);
        let hours=(model.hours(true)+2) as f64;
        let left=self.macro_economy.spare_hours(&o.center,input.hours);
        // Keep the named 50 kg mill collection in both alternatives.
        available(steel-i64::from(BOX_KG)) && left>=hours-6. && (!available(steel) || left<hours)
    }

    fn parts_route(&self,from:&Vehicle,to:&Vehicle,day:i64)->Option<(Transfer,Plan)> {
        let source=self.stocked_box(from,day)?;
        let target=to.approved(day)?;
        let o=&source.owner;
        let b=&self.armies.motors.chassis;
        if from.model()==to.model() || from.approved(day).is_none() || target.owner!=*o
            || to.available()!=0 || self.pending_box(target) || !self.at_parts_shop(to,o)
            || !self.tank_paid(from) || !self.uncontested_chassis(b.deliveries.get(&source.slot())?)
            || b.permits.values().any(|p|p.owner==*o && p.center==target.center)
            || !self.player_directs(o) && self.active_opponent(o).is_none()
            || !self.technology_known_by(o,TOPIC,day-1) || self.org_registry.allocation.stopped(o,"steel")
            || self.org_registry.allocation.stopped(&target.army,"steel"){return None;}
        self.rail_yard(&source.center,o)?;
        let at=day.checked_mul(MINUTES_PER_DAY)?;
        let p=self.rail_link(&source.center,&target.center,at,BOX_KG)?;
        let rate=self.macro_economy.local.get(&source.center)?.paid_sector_work(at)[1].0?;
        let t=Transfer{owner:o.clone(),from:source.center.clone(),to:target.center.clone(),day,
            source:source.day,recipient:target.day,edge:p.route().legs.first()?.segment_id.clone(),
            fare:p.fare_centimes(),rate};
        self.rail_budget(source,t.total()?).then_some((t,p))
    }
    pub(in crate::formal_bootstrap::army::motor::chassis) fn parts_choices(&self,owner:&str)->Vec<(String,String)>{
        let b=&self.armies.motors.chassis;
        let mut rows=Vec::new();
        let day=self.clock.current_day()+1;
        if let Some(t)=b.parts.orders.get(owner) {
            rows.push((format!("{PREFIX}cancel"),format!("撤回第{}日 {} → {} 修理包调拨单",t.day,t.from,t.to)));
        }
        for v in b.tanks.values().filter(|v|v.jobs.last().is_some_and(|j|j.owner==owner)) {
            let Some(j)=v.approved(day) else{continue;};
            let Some(s)=self.stocked_box(v,day) else{continue;};
            rows.push((String::new(),format!("{} · {}第{}日合标 · 第{}日修理包60千克在库",j.center,v.model().label(),j.day,s.day)));
            if b.parts.orders.contains_key(owner){continue;}
            for dest in b.tanks.values(){
                if let Some((t,_))=self.parts_route(v,dest,day) {
                    rows.push((t.key(),format!("调拨60千克修理包 · {} → {} · 第{}日装车2工时及铁路票共{} · 到站后另签卸装",
                        t.from,t.to,t.day,self.organization_currency(owner).amount(t.total().unwrap()))));
                }
            }
        }
        for (&id,r) in b.parts.trips.iter().filter(|(_,r)|r.t.owner==owner) {
            let state=if self.part_used(id){"已装用"}else if r.received.is_some(){"到站待装"}else{"在途"};
            rows.push((String::new(),format!("修理包 #{id} · {} → {} · {state}",r.t.from,r.t.to)));
        }
        rows
    }
    pub(in crate::formal_bootstrap::army::motor::chassis) fn sign_parts(&mut self,o:&str,key:&str)->io::Result<()>{
        if key==format!("{PREFIX}cancel"){self.armies.motors.chassis.parts.orders.remove(o);return Ok(());}
        let b=&self.armies.motors.chassis;
        if self.player_directs(o) && !b.parts.orders.contains_key(o) {
            let choice=b.tanks.values().filter(|v|v.jobs.last().is_some_and(|j|j.owner==o)).find_map(|v|
                b.tanks.values().find_map(|w|self.parts_route(v,w,self.clock.current_day()+1).filter(|(t,_)|t.key()==key)));
            if let Some((t,_))=choice{
                self.armies.motors.chassis.parts.orders.insert(o.into(),t);
                return Ok(());
            }
        }
        Err(invalid("修理包或线路报价失效"))
    }
}

impl InitialWorld {
    pub(super) fn dispatch_parts(&mut self,day:i64,minute:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()> {
        let permits=std::mem::take(&mut self.armies.motors.chassis.parts.orders);
        let b=&self.armies.motors.chassis;
        let sources=b.tanks.iter().filter(|(_,v)|v.approved(day).is_some() && self.stocked_box(v,day).is_some())
            .map(|(s,_)|s.clone()).collect::<Vec<_>>();
        if sources.is_empty(){return Ok(());}
        let destinations=b.tanks.iter().filter(|(_,v)|v.available()==0 && v.approved(day).is_some())
            .map(|(s,_)|s.clone()).collect::<Vec<_>>();
        for src in sources {
            for dst in &destinations {
                let b=&self.armies.motors.chassis;
                let Some((t,p))=self.parts_route(&b.tanks[&src],&b.tanks[dst],day) else{continue;};
                if p.first_departure_minute()!=minute || self.transport.migration_clock()!=minute {continue;}
                if let Some(signed)=permits.get(&t.owner) {
                    if signed!=&t {continue;}
                }else if self.player_directs(&t.owner) || !local.get(&t.to)
                    .is_some_and(|i|self.parts_need(b.tanks[dst].jobs.last().unwrap(),i)) {continue;}
                let o=self.stocked_box(&b.tanks[&src],day).unwrap().clone();
                let Ok(worker)=self.ledger.opening_class_account(&t.from,0) else{continue;};
                let key=t.batch();
                if self.ledger.has_payment_batch(&key) || self.ledger.retired_order(&key) || self.ledger.payment(&key).is_some()
                    || self.ledger.room_for_receipt(&worker).unwrap_or(0)<t.rate*LOAD_HOURS
                    || self.ledger.room_for_receipt(TRANSPORT_ACCOUNT).unwrap_or(0)<t.fare
                    || t.bills(0,worker.clone()).iter().any(|(k,..)|self.ledger.retired_order(k) || self.ledger.payment(k).is_some())
                    || !self.rail_payment(&o,t.total().unwrap(),&t.from,LOAD_HOURS,day,local)? {continue;}
                let payer=self.ledger.treasury_account(&o.owner)?;
                let arrival=p.arrival_minute();
                let pending=self.transport.prepare_trade(p)?;
                let rows=t.bills(pending.id(),worker);
                let legs=rows.iter().map(|(id,to,n,kind,k)|PaymentLeg{id,from:&payer,to,amount:*n,kind,reference:k}).collect::<Vec<_>>();
                self.ledger.batch_payment(&key,&legs,minute,&BTreeMap::new())?;
                self.armies.motors.chassis.parts.trips.insert(pending.commit(),Shipment{t,arrival,received:None});
                break;
            }
        }
        Ok(())
    }
    pub(super) fn parts_ids(&self)->impl Iterator<Item=u64>+'_ {
        self.armies.motors.chassis.parts.trips.iter().filter_map(|(&id,r)|r.received.is_none().then_some(id))
    }
    pub(super) fn settle_parts(&mut self){
        let now=self.clock.snapshot().total_minutes;
        for (&id,r) in &mut self.armies.motors.chassis.parts.trips{
            if r.received.is_some() || self.transport.completed(id)!=r.t.to.strip_prefix("market:center:"){continue;}
            let market=&self.macro_economy.markets()[&self.macro_economy.local[&r.t.from].unit].id;
            self.transport.earn_line_fare(id,market);
            self.transport.finish(id);
            r.received=Some(now);
        }
    }
    pub(in crate::formal_bootstrap::army::motor::chassis) fn parts_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(TOPIC){return;}
        let b=&self.armies.motors.chassis;
        if let Some(p)=b.permits.get(owner).filter(|p|p.owner==owner){
            if let Some(f)=p.kit.as_ref().and_then(|k|k.fitting.as_ref()){out.signed(TOPIC,p.day,&p.center,f.label());}
        }
        if let Some(t)=b.parts.orders.get(owner){out.signed(TOPIC,t.day-1,&t.from,format!("调拨一包至{}",t.to));}
        for o in b.tanks.values().flat_map(|v|&v.jobs).filter(|o|o.owner==owner && o.fitting().is_some()){
            if !self.uncontested_chassis(o){continue;}
            match o.fitting().unwrap(){
                Fitting::Equip=>out.installed(TOPIC,i64::from(o.day),&o.center,format!("{}统一轴座及60千克修理包",o.series().unwrap().label())),
                Fitting::Replenish=>out.installed(TOPIC,i64::from(o.day),&o.center,"补制60千克修理包"),
                Fitting::Install(_)=>out.used(TOPIC,i64::from(o.day),&o.center,1,"包跨型实装修理件"),
            }
        }
    }
    pub(in crate::formal_bootstrap::army::motor::chassis) fn spare_paid(&self,o:&Order)->bool{
        let Some(Fitting::Install(id))=o.fitting() else{return true;};
        let b=&self.armies.motors.chassis;
        let Some(r)=b.parts.trips.get(id) else{return false;};
        r.t.uncontested(self) && b.tanks.get(&depot(&r.t.owner,&r.t.from)).is_some_and(|v|
            v.jobs.iter().any(|s|s.day==r.t.source && s.makes_box() && self.uncontested_chassis(s)))
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap::army::motor::chassis) fn validate_parts(&self)->io::Result<()>{
        let b=&self.armies.motors.chassis;
        let bad=||invalid("装甲标准件改装、调拨或装用不符");
        let net=self.transport.network();
        let now=self.clock.snapshot().total_minutes;
        let mut sent=BTreeSet::new();
        let mut used=BTreeSet::new();
        for (owner,t,event) in b.parts.orders.iter().map(|(owner,t)|(owner,t,None))
            .chain(b.parts.trips.iter().map(|(&id,r)|(&r.t.owner,&r.t,Some((id,r))))){
            if t.owner!=*owner || t.from==t.to || t.total().is_none() || t.day<=i64::from(t.source)
                || t.day>self.clock.current_day()+1 || !self.technology_known_by(owner,TOPIC,t.day-1)
                || !sent.insert((owner,&t.from,t.source)){return Err(bad());}
            let from=b.tanks.get(&depot(owner,&t.from)).ok_or_else(bad)?;
            let to=b.tanks.get(&depot(owner,&t.to)).ok_or_else(bad)?;
            let source=from.jobs.iter().find(|j|j.day==t.source && j.makes_box()).ok_or_else(bad)?;
            let dest=to.approved(t.day).ok_or_else(bad)?;
            let edge=net.segment(&t.edge).ok_or_else(bad)?;
            let a=t.from.strip_prefix("market:center:").ok_or_else(bad)?;
            let z=t.to.strip_prefix("market:center:").ok_or_else(bad)?;
            if from.approved(t.day).is_none_or(|j|j.series()!=source.series()) || dest.day!=t.recipient || dest.series()==source.series()
                || edge.id!=t.edge || edge.mode!=TransportMode::Rail || !edge.bidirectional || edge.prototype_only
                || !net.evidence(&t.edge).is_some_and(|n|n.opened_on.is_some())
                || !((edge.from==a && edge.to==z)||(edge.from==z && edge.to==a)){return Err(bad());}
            let Some((id,r))=event else{
                if t.day!=self.clock.current_day()+1{return Err(bad());}
                continue;
            };
            let minute=t.day.checked_mul(MINUTES_PER_DAY).ok_or_else(bad)?;
            let payer=format!("account:treasury:{owner}");
            let worker=self.ledger.opening_class_account(&t.from,0)?;
            if id==0 || minute>now || r.arrival<=minute || !self.ledger.has_payment_batch(&t.batch())
                || t.bills(id,worker).iter().any(|(k,target,n,kind,reference)|
                    self.ledger.payment_minute(k)!=Some(minute) || !self.ledger.has_payment(k,&payer,target,*n,kind,reference)){
                return Err(bad());
            }
            if let Some(m)=r.received {
                if m<r.arrival || m>now || self.transport.plan(id).is_some(){return Err(bad());}
            }else{
                let p=self.transport.plan(id).ok_or_else(bad)?;
                if self.transport.traffic(id)!=Some(Traffic::Trade) || self.transport.held(id).is_some()
                    || p.load_units()!=1 || p.route().legs.len()!=1 || p.route().legs[0].segment_id!=t.edge
                    || p.route().from!=a || p.route().to!=z || p.first_departure_minute()!=minute
                    || p.arrival_minute()!=r.arrival || p.fare_centimes()!=t.fare{return Err(bad());}
            }
        }
        for p in b.permits.values(){
            if let Some(k)=p.kit.as_ref().filter(|k|k.fitting.is_some()){
                if !k.service() || !k.model.medium_family() || !self.technology_known_by(&p.owner,TOPIC,p.day){return Err(bad());}
            }
        }
        for (o,paid) in b.paid().map(|o|(o,true)).chain(b.quotes.values().map(|o|(o,false))){
            let Some(f)=o.fitting() else{continue;};
            let day=i64::from(o.day);
            let v=b.tanks.get(&o.slot()).ok_or_else(bad)?;
            if !o.kit.as_ref().is_some_and(|k|k.target.service() && k.target.model.medium_family())
                || !self.technology_known_by(&o.owner,TOPIC,day-1)
                || v.approved(day).is_none()!=matches!(f,Fitting::Equip)
                || !v.jobs.iter().rev().find(|j|j.day<o.day).is_some_and(|j|j.series()==o.series()){return Err(bad());}
            if let Fitting::Install(id)=f{
                let r=b.parts.trips.get(id).ok_or_else(bad)?;
                if r.t.owner!=o.owner || r.t.to!=o.center || !r.received.is_some_and(|m|m<=day*MINUTES_PER_DAY)
                    || paid && !used.insert(id)
                    || !b.tanks.get(&depot(&r.t.owner,&r.t.from)).is_some_and(|src|
                        src.jobs.iter().any(|j|j.day==r.t.source && j.series()!=o.series())){return Err(bad());}
            }
        }
        Ok(())
    }
}
