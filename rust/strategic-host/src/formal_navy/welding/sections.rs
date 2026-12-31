//! Two equal DD side panels are made in different government yards.
//! The visiting one travels on an actual troop transport. It cannot be
//! charged to a second hull, even while the ship is denied entry.
use super::*;

pub(super) const SUBJECT:&str="sectional_shipbuilding";

#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Lift {
    pub(super) local:usize,
    pub(super) remote:usize,
    carrier:String,
    voyage:FleetVoyage,
    fuel:u64,
    burn:u64,
    unloaded:Option<i64>,
    lost:Option<i64>,
    // Any requalification, joining and proof shifts occur at destination.
    pub(super) fitting:Vec<Shift>,
}

impl Lift {
    // Game schedule: at most two production shifts per yard. Count one
    // day saved only when both yards actually welded on that same day.
    // Coupon work, inspection, repairs and paid final joining never count.
    fn parallel(&self,b:&Book)->i64 {
        let actual=|s:&Shift|matches!(s.task,Task::Root|Task::Cover);
        b.sections[self.local].work.iter().filter(|s|actual(s)
            && b.sections[self.remote].work.iter().any(|o|actual(o) && o.day==s.day)).count().min(2) as i64
    }
    fn aboard(&self)->bool {self.unloaded.is_none() && self.lost.is_none()}
    pub(super) fn accepted(&self)->bool {self.fitting.last().is_some_and(|s|s.task==Task::Proof)}
    pub(super) fn active(&self)->bool {self.lost.is_none()}
    pub(super) fn landed(&self)->Option<i64> {self.unloaded}
    pub(super) fn next(&self,local:&Section,pool:&str,day:i64)->Option<Task> {
        self.next_after(local,pool,day,&self.fitting)
    }
    fn next_after(&self,local:&Section,pool:&str,day:i64,prior:&[Shift])->Option<Task> {
        if day<=self.unloaded? || prior.last().is_some_and(|s|s.task==Task::Proof) {return None;}
        let mut run=Run::default();
        for s in local.work.iter().chain(prior) {run.add(s);}
        match run.next(day,pool) {
            t @ (Task::Practice|Task::BreakTest)=>Some(t),
            _ if prior.iter().any(|s|s.task==Task::Join)=>Some(Task::Proof),
            _=>Some(Task::Join),
        }
    }
    pub(super) fn clear(&self,w:&InitialWorld,local:&Section)->bool {
        let other=&w.navy.welding.sections[self.remote];
        self.active() && other.clear(w) && self.fitting.iter().all(|s|local.shift_clear(w,s))
    }
}

impl Book {
    pub(super) fn loss_day(&self,i:usize)->Option<i64> {
        self.lifts.iter().find(|r|r.remote==i && !r.active())?.lost
    }
    pub(super) fn lift(&self,i:usize)->Option<&Lift> {
        self.lifts.iter().rev().find(|r|r.active() && (r.local==i || r.remote==i))
    }
    pub(super) fn paired(&self,i:usize)->Option<usize> {
        self.lift(i).filter(|r|r.local==i && r.accepted()).map(|r|r.remote)
    }
    pub(super) fn joining(&self,owner:&str,port:&str)->Option<&Lift> {
        let i=self.open(owner,port)?;
        self.lift(i).filter(|r|r.local==i && r.landed().is_some() && !r.accepted())
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap::navy) fn panel_days(&self,section:Option<usize>)->i64 {
        let b=&self.navy.welding;
        self.panel_count(section)+section.and_then(|i|b.lift(i))
            .filter(|r|r.accepted()).map_or(0,|r|r.parallel(b))
    }
    pub(in crate::formal_bootstrap::navy) fn waiting_sections(&self,owner:&str,port:&str)->bool {
        let b=&self.navy.welding;
        b.open(owner,port).is_some_and(|i|b.lift(i).is_some_and(|r|r.local==i && !r.accepted()))
    }
    pub(in crate::formal_bootstrap::navy) fn section_aboard(&self,fleet:&str)->bool {
        self.navy.welding.lifts.iter().any(|r|r.carrier==fleet && r.aboard())
    }
    pub(in crate::formal_bootstrap::navy) fn section_destination(&self,fleet:&str,port:&str)->bool {
        self.navy.welding.lifts.iter().filter(|r|r.carrier==fleet && r.aboard())
            .all(|r|self.navy.welding.sections[r.local].port==port)
    }

    // Hold a full transport, including its escort, for a single crated
    // 900 kg panel. No additional invented shipping, fuel or free berths.
    fn panel_offer(&self,owner:&str,id:&str,to:&str)->Option<Lift> {
        let day=self.clock.current_day();
        let b=&self.navy.welding;
        let f=self.navy.fleets.get(id)?;
        let NavalStation::Port(from)=&f.station else {return None};
        if f.government!=owner || !self.diplomatic_actor(owner) || from==to || f.voyage.is_some() || f.embarked_army.is_some()
            || f.ships.transports==0 || f.integrity_bp<7000 || f.readiness_bp<2000 || f.repairing
            || f.blockade_target.is_some() || self.navy.convoys.contains_key(id) || self.navy.ai_patrols.contains_key(id)
            || b.lifts.iter().any(|r|r.carrier==id && (r.aboard() || r.voyage.departure_day>=day
                || r.unloaded==Some(day) || r.lost==Some(day)))
            || !self.domestic_yard(owner,from) || !self.domestic_yard(owner,to)
            || self.navy.shipyards.values().any(|o|!o.completed && o.port_id==to) {return None;}
        let local=self.available_section(owner,to)?;
        let remote=self.available_section(owner,from)?;
        if b.lift(local).is_some() || b.lift(remote).is_some() || b.sections[local].center==b.sections[remote].center {return None;}
        let voyage=self.fleet_voyage(id,NavalStation::Port(to.into())).ok()?;
        if !voyage.route_ids.iter().all(|r|self.passage_open(owner,r))
            || self.check_fleet_voyage_fuel(id,&voyage).is_err() {return None;}
        Some(Lift{local,remote,carrier:id.into(),voyage,fuel:f.fuel_milli,burn:f.daily_coal_milli(),
            unloaded:None,lost:None,fitting:Vec::new()})
    }
    pub(in crate::formal_bootstrap) fn section_record(&self,owner:&str,day:i64)->bool {
        let rows=&self.navy.welding.sections;
        let mut first:Option<(&String,&String)>=None;
        for s in rows {
            if s.owner!=owner || !s.accepted() || s.work.last().is_none_or(|a|a.day>day) {continue;}
            let pair=(&s.port,&s.center);
            if first.is_some_and(|(p,c)|p!=pair.0 && c!=pair.1) {return true;}
            first.get_or_insert(pair);
        }
        false
    }
    pub(in crate::formal_bootstrap) fn section_site(&self,owner:&str)->bool {
        let day=self.clock.current_day();
        if !self.section_record(owner,day) {return false;}
        self.panel_candidates(owner).next().is_some()
    }
    fn panel_candidates<'a>(&'a self,owner:&'a str)->impl Iterator<Item=Lift>+'a {
        self.navy.fleets.values().filter(move |f|f.government==owner && f.ships.transports>0)
            .flat_map(move |f|self.navy.welding.sections.iter().filter(move |s|s.owner==owner && s.order.is_none()
                && !s.lost && s.accepted()).filter_map(move |s|self.panel_offer(owner,&f.id,&s.port)))
    }

    fn send_panel(&mut self,owner:&str,lift:Lift,player:bool)->io::Result<()> {
        let day=self.clock.current_day();
        if !self.technology_known_by(owner,SUBJECT,day) || !self.public_works_authorized(owner,player.then_some(self.player.as_str()))
            || self.player_directs(owner)!=player {return Err(invalid("分段调运权限或技术不足"));}
        let target=self.navy.welding.sections[lift.local].port.clone();
        self.dock_naval_fleet(owner,&lift.carrier,&target)?;
        self.navy.welding.lifts.push(lift);
        Ok(())
    }

    pub(in crate::formal_bootstrap::navy) fn receive_sections(&mut self,day:i64) {
        for i in 0..self.navy.welding.lifts.len() {
            let r=&self.navy.welding.lifts[i];
            if !r.aboard() {continue;}
            let s=&self.navy.welding.sections[r.local];
            let f=&self.navy.fleets[&r.carrier];
            if f.integrity_bp==0 || f.ships.transports==0 {
                let remote=r.remote;
                self.navy.welding.lifts[i].lost=Some(day);
                self.navy.welding.sections[remote].lost=true;
            } else if f.voyage.is_none() && day>=r.voyage.arrival_day && f.government==s.owner
                && matches!(&f.station,NavalStation::Port(p) if p==&s.port) && self.domestic_yard(&s.owner,&s.port) {
                self.navy.welding.lifts[i].unloaded=Some(day);
            }
        }
    }
    pub(in crate::formal_bootstrap::navy) fn review_sections(&mut self,day:i64)->io::Result<()> {
        if self.navy.welding.sections.len()<2 || crate::calendar::date_at_day(day).0<1942 {return Ok(());}
        let owners=self.navy.welding.sections.iter().filter(|s|!s.lost && s.order.is_none() && s.accepted())
            .map(|s|s.owner.clone()).collect::<BTreeSet<_>>();
        for owner in owners {
            if self.player_directs(&owner) || !self.public_works_authorized(&owner,None)
                || !self.technology_known_by(&owner,SUBJECT,day) || self.active_opponent(&owner).is_some() {continue;}
            let offer=self.panel_candidates(&owner).find(|r|{
                let p=&self.navy.welding.sections[r.local].port;
                self.naval_demand(&owner,p) && !self.navy.destroyers.keys().any(|k|self.navy.shipyards[k].port_id==*p
                    && self.navy.fleets[&self.navy.shipyards[k].fleet].government==owner)
            });
            if let Some(r)=offer {self.send_panel(&owner,r,false)?;}
        }
        Ok(())
    }

    pub(super) fn validate_lifts(&self)->io::Result<()> {
        let b=&self.navy.welding;
        let now=self.clock.current_day();
        let mut remote=BTreeSet::new();
        let mut locked=BTreeSet::new();
        let mut carriers=BTreeMap::new();
        let mut destinations=BTreeMap::new();
        for r in &b.lifts {
            let local=b.sections.get(r.local).ok_or_else(||invalid("合拢本地船段缺失"))?;
            let other=b.sections.get(r.remote).ok_or_else(||invalid("外运船段缺失"))?;
            let f=self.navy.fleets.get(&r.carrier).ok_or_else(||invalid("分段运输舰缺失"))?;
            let v=&r.voyage;
            let start=v.departure_day;
            let gov=&local.owner;
            if !(1..=now).contains(&start) || v.arrival_day<=start || v.arrival_day>start.saturating_add(3650)
                || local.port==other.port || local.center==other.center || other.owner!=*gov || f.government!=*gov
                || !remote.insert(r.remote) || r.active() && (!locked.insert(r.local) || !locked.insert(r.remote))
                || r.lost.is_some()!=other.lost || other.lost && other.order.is_some()
                || ![local,other].iter().all(|s|s.accepted() && s.work.last().unwrap().day<=start)
                || !self.technology_known_by(gov,SUBJECT,start) || r.burn==0
                || r.burn.checked_mul((v.arrival_day-start) as u64+1).is_none_or(|c|c>r.fuel)
                || v.destination!=NavalStation::Port(local.port.clone()) || v.route_ids.is_empty()
                || r.lost.is_some_and(|d|d<start || d>now || r.unloaded.is_some())
                || r.unloaded.is_some_and(|d|d<v.arrival_day || d>now)
                || r.aboard() && (f.ships.transports==0 || f.embarked_army.is_some() || self.navy.convoys.contains_key(&r.carrier)
                    || f.voyage.as_ref().is_some_and(|route|route.destination!=v.destination || route.departure_day<start
                        || route.departure_day==start && (route.route_ids!=v.route_ids || route.arrival_day!=v.arrival_day)))
                || r.fitting.iter().enumerate().any(|(n,s)|s.day<=0 || s.day>now ||
                    r.next_after(local,&s.pool,s.day,&r.fitting[..n])!=Some(s.task))
                || r.active() && (local.lost || other.order!=local.order || local.order.as_ref().is_some_and(|key|
                    !r.accepted() || self.ledger.payment_minute(&format!("{key}:steel"))
                        .is_none_or(|m|m/DAY<r.fitting.last().unwrap().day))) {
                return Err(invalid("分段造船承运、合拢或验收凭据不符"));
            }
            let end=r.lost.or(r.unloaded).unwrap_or(i64::MAX);
            if carriers.insert(&r.carrier,end).is_some_and(|d|d>=start)
                || destinations.insert(r.local,r.lost.unwrap_or(i64::MAX)).is_some_and(|d|d>start) {
                return Err(invalid("运输舰或合拢储位重复占用"));
            }
            let ports=&catalogue()?.ports;
            let mut at=ports.get(&other.port).ok_or_else(||invalid("分段发运港无记录"))?.transport_node_id.as_str();
            for edge in &v.route_ids {
                let seg=self.transport.network().segment(edge).ok_or_else(||invalid("分段航路缺失"))?;
                if seg.mode!=TransportMode::Shipping || seg.prototype_only {return Err(invalid("分段运单非正式海路"));}
                at=if seg.from==at {&seg.to} else if seg.to==at {&seg.from} else {return Err(invalid("分段航路断开"));};
            }
            if ports.get(&local.port).is_none_or(|p|p.transport_node_id!=at) {return Err(invalid("分段送达港不符"));}
        }
        Ok(())
    }

    pub(super) fn section_options(&self,owner:&str,out:&mut Vec<(String,String)>) {
        if !self.technology_known_by(owner,SUBJECT,self.clock.current_day()) {return;}
        let Ok(c)=catalogue() else {return};
        let b=&self.navy.welding;
        for r in &b.lifts {
            let a=&b.sections[r.local];
            if a.owner!=owner || a.order.is_some() {continue;}
            let src=&c.ports[&b.sections[r.remote].port].name;
            let dst=&c.ports[&a.port].name;
            let detail=format!("已合拢验收，新单抵2000千克钢，预制省2日，实班并行再省{}日",r.parallel(b));
            let status=if r.lost.is_some() {"船段已损失"} else if r.aboard() {"在船，未卸货"}
                else if r.accepted() {detail.as_str()}
                else {"已卸货，须签工令完成合拢和复验"};
            out.push((String::new(),format!("{src}至{dst} · {} · 第{}日装船 · {status}",r.carrier,r.voyage.departure_day)));
        }
        for r in self.panel_candidates(owner) {
            let src=&c.ports[&b.sections[r.remote].port].name;
            let dst=&c.ports[&b.sections[r.local].port].name;
            out.push((r.key(),format!("派{}从{src}送900千克驱逐舰段至{dst} · 预计第{}日到 · 占整队、逐日耗煤{}千克，卸货后另签合拢工令",r.carrier,r.voyage.arrival_day,r.burn)));
        }
    }
    pub(super) fn order_lift(&mut self,owner:&str,key:&str)->io::Result<()> {
        let r=self.panel_candidates(owner).find(|r|r.key()==key).ok_or_else(||invalid("分段运单条件已变"))?;
        self.send_panel(owner,r,true)
    }
    pub(super) fn panel_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        if !out.has(SUBJECT) {return;}
        let Ok(c)=catalogue() else {return};
        for r in &self.navy.welding.lifts {
            let s=&self.navy.welding.sections[r.local];
            if s.owner!=owner || !r.clear(self,s) || !s.clear(self) {continue;}
            let name=&c.ports[&s.port].name;
            if !r.accepted() {out.signed(SUBJECT,r.voyage.departure_day,name,"两厂锁定，待交齐并合拢验收");continue;}
            out.installed(SUBJECT,r.fitting.last().unwrap().day,name,"两厂分段合拢验收");
            if let Some(key)=&s.order {
                let pay=format!("{key}:steel");
                if let Some(m)=self.ledger.payment_minute(&pay).filter(|_|!self.ledger.disputed(&pay)) {
                    out.used(SUBJECT,m/DAY,name,2,"件合拢船段");
                }
            }
        }
    }
}

impl Lift {
    fn key(&self)->String {
        format!("lift:{}:{}:{}:{}:{}",self.remote,self.local,self.voyage.departure_day,self.voyage.arrival_day,self.carrier)
    }
}
