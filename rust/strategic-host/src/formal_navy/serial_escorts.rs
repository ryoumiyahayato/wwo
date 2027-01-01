//! Two separate 500 t escorts use one slip. The second hull reuses the
//! first setup. The game charges both steel lots in full, and saves 20 t
//! of construction coal, one machinery set and 20 slip-days on the repeat.
use super::*;

pub(super) const SERIES:Design=Design{
    subject:"standardized_escort_ships",code:"de2",prefix:"fleet:series:",
    materials:[("steel",700_000),("coal",180_000),("machinery",9_000)],days:100,
    ships:||ShipComposition{escorts:2,..Default::default()},
};

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap::navy) struct Batch {
    order:Commission,
    hulls:[Hull;2],
}
#[derive(Default,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Hull {
    service:adoption::Service,
    loss:Option<(i64,u64,String)>,
    retired:Option<i64>,
}
fn name(key:&str,i:usize)->String {format!("{}{i}:{key}",SERIES.prefix)}
fn split(id:&str)->Option<(&str,usize)> {
    let (n,k)=id.strip_prefix(SERIES.prefix)?.split_once(':')?;
    Some((k,match n {"0"=>0,"1"=>1,_=>return None}))
}
impl Batch {
    pub(in crate::formal_bootstrap::navy) fn record(&mut self,i:usize,day:i64,ticket:u64,edge:&str){
        self.hulls[i].service.escort=Some((day,ticket,edge.into()));
    }
    pub(super) fn new(order:Commission)->Self {Self{order,hulls:Default::default()}}
    fn live(&self)->bool {self.hulls.iter().any(|r|r.loss.is_none() && r.retired.is_none())}
}
impl NavyBook {
    fn series_hull_mut(&mut self,id:&str)->Option<&mut Hull>{
        let (key,i)=split(id)?;
        Some(&mut self.series.get_mut(key)?.hulls[i])
    }
    pub(in crate::formal_bootstrap::navy) fn series_departure(&mut self,id:&str,day:i64) {
        if let Some(h)=self.series_hull_mut(id){h.service.sailed=Some(day);}
    }
}
impl InitialWorld {
    pub(in crate::formal_bootstrap::navy) fn serial_position<'a>(&self,id:&'a str)->Option<(&'a str,usize)> {
        split(id).filter(|(k,_)|self.navy.series.contains_key(*k))
    }
    // The original surface damage formula is applied only to the screen.
    // The convoy neither fires an offensive salvo nor acquires sea control.
    pub(in crate::formal_bootstrap::navy) fn settle_series_contacts(&mut self,day:i64){
        let mut hits=Vec::new();
        for (id,m) in &self.navy.convoys {
            let Some((k,i))=self.serial_position(id) else{continue};
            let Some((d,t,e))=&self.navy.series[k].hulls[i].service.escort else{continue};
            if *d!=day || *t!=m.ticket {continue;}
            let f=&self.navy.fleets[id];
            let NavalStation::Sea{zone,route_id}=&f.station else{continue};
            if e!=route_id || f.escort_power()==0 {continue;}
            let foe=self.navy.fleets.values().filter(|b|b.blockade_target.as_ref()==Some(&f.government)
                && self.naval_war(&f.government,&b.government)
                && matches!(&b.station,NavalStation::Sea{zone:z,..} if zone==z))
                .map(|b|b.effective_power()).max().unwrap_or(0);
            if foe>0 {hits.push((id.clone(),(foe*1200/f.escort_power()).clamp(100,4000) as u16));}
        }
        for (id,loss) in hits {
            let f=self.navy.fleets.get_mut(&id).unwrap();
            f.integrity_bp=f.integrity_bp.saturating_sub(loss);
            f.readiness_bp=f.readiness_bp.saturating_sub(loss/4);
            if f.integrity_bp==0 {
                let h=self.navy.series_hull_mut(&id).unwrap();
                h.loss=h.service.escort.clone();
                self.navy.convoys.remove(&id);
                self.navy.ai_patrols.remove(&id);
                self.navy.fleets.remove(&id);
            }
        }
    }
    pub(in crate::formal_bootstrap::navy) fn series_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        let topic=SERIES.subject;
        if !out.has(topic) && !out.has("convoy_escort"){return;}
        let Ok(c)=catalogue() else{return};
        for (k,b) in &self.navy.series {
            let o=&self.navy.shipyards[k];
            if self.navy.fleets[&o.fleet].government!=owner || self.ledger.disputed(k)
                || SERIES.materials.iter().any(|(g,_)|self.ledger.disputed(&format!("{k}:{g}"))){continue;}
            let port=&c.ports[&o.port_id].name;
            if !o.completed && out.has(topic) {out.signed(topic,b.order.minute/MINUTES_PER_DAY,port,"两艘同型舰已付料，占用同一船台");}
            for (i,h) in b.hulls.iter().enumerate(){
                let Some(d)=h.service.delivered else{continue};
                let ship=format!("{port} · {k} 第{}舰",i+1);
                if out.has(topic){
                    let status=if let Some((day,t,_))=&h.loss {format!("已交付，第{day}日护航{t}号货单时损失")}
                        else if let Some(day)=h.retired {format!("已交付，第{day}日退役")}else{"已交舰".into()};
                    out.installed(topic,d,&ship,status);
                    if let Some(day)=h.service.sailed {out.used(topic,day,&ship,1,"艘出航");}
                }
                if let Some((day,t,_))=&h.service.escort {
                    for id in [topic,"convoy_escort"] {
                        if out.has(id){out.used(id,*day,format!("{ship} · 订舱{t}"),1,"艘实护航");}
                    }
                }
            }
        }
    }
    pub(super) fn validate_series(&self)->io::Result<()> {
        let bad=||invalid("批量护航舰的原舰实绩、船台、付款、交付或退役不符");
        let now=self.clock.current_day();
        for (k,(day,t,e)) in &self.navy.series_watch {
            let c=self.navy.destroyers.get(k).ok_or_else(bad)?;
            let o=self.navy.shipyards.get(k).ok_or_else(bad)?;
            if *day>now || *t==0 || !catalogue()?.routes.contains_key(e) || !o.completed
                || self.panel_count(c.section)!=2 || c.service.delivered.is_none_or(|d|d>*day)
                || c.service.escort.as_ref().is_none_or(|(d,_,_)|d<day){return Err(bad());}
        }
        for (k,b) in &self.navy.series {
            let c=&b.order;
            let o=self.navy.shipyards.get(k).ok_or_else(bad)?;
            let f=self.navy.fleets.get(&o.fleet).ok_or_else(bad)?;
            let owner=&f.government;
            let day=c.minute/MINUTES_PER_DAY;
            let payer=format!("account:treasury:{owner}");
            let seller=Ledger::market_account_id(&c.market);
            if !(0..=self.clock.snapshot().total_minutes).contains(&c.minute)
                || !k.strip_prefix(&format!("{}:{}:",SERIES.code,c.minute)).is_some_and(|n|n.parse::<u64>().is_ok_and(|v|v.to_string()==n))
                || !self.series_basis(owner,day,Some(&o.port_id),false)
                || !self.technology_known_by(owner,SERIES.subject,day) || !self.technology_known_by(owner,"convoy_escort",day)
                || !self.ledger.has_payment_batch(k) || o.ships!=(SERIES.ships)() || o.completes_day!=day+SERIES.days
                || c.section.is_some() || c.lookout.is_some() || !c.magazines.is_empty() || c.service.delivered.is_some()
                || c.service.sailed.is_some() || c.service.escort.is_some()
                || b.hulls[0].service.delivered!=b.hulls[1].service.delivered
                || SERIES.materials.iter().enumerate().any(|(i,(g,_))|{
                    let line=format!("{k}:{g}");
                    c.prices[i]<=0 || self.ledger.payment_minute(&line)!=Some(c.minute)
                        || !self.ledger.has_payment(&line,&payer,&seller,c.prices[i],"goods",g)
                }){return Err(bad());}
            for (i,h) in b.hulls.iter().enumerate(){
                let id=name(k,i);
                let live=self.navy.fleets.get(&id);
                if !h.service.valid(o,now,true) || o.completed!=h.service.delivered.is_some()
                    || h.loss.is_some() && (h.retired.is_some() || h.loss!=h.service.escort)
                    || h.retired.is_some_and(|d|d>now || h.service.delivered.is_none_or(|s|s>d)
                        || h.service.sailed.is_some_and(|s|s>d) || h.service.escort.as_ref().is_some_and(|(s,_,_)|*s>d))
                    || live.is_some()!=(o.completed && h.loss.is_none() && h.retired.is_none())
                    || live.is_some_and(|v|v.government!=*owner || v.home_port_id!=o.port_id || v.ships!=hull()
                        || v.blockade_target.is_some() || v.embarked_army.is_some() || v.integrity_bp==0){return Err(bad());}
            }
        }
        if self.navy.fleets.keys().any(|id|id.starts_with(SERIES.prefix) && !self.serial_escort(id)){return Err(bad());}
        Ok(())
    }
    pub fn serial_escort(&self,id:&str)->bool {
        split(id).is_some_and(|(k,i)|self.navy.series.get(k).is_some_and(|b|{
            let h=&b.hulls[i];
            h.service.delivered.is_some() && h.loss.is_none() && h.retired.is_none()
        }))
    }
    fn series_basis(&self,owner:&str,day:i64,port:Option<&str>,live:bool)->bool {
        self.navy.series_watch.iter().any(|(k,(d,_,_))|{
            let Some(c)=self.navy.destroyers.get(k) else{return false};
            let Some(o)=self.navy.shipyards.get(k) else{return false};
            *d<=day && c.service.delivered.is_some_and(|t|t<=*d) && self.panel_count(c.section)==2
                && port.is_none_or(|p|p==o.port_id) && self.navy.fleets.get(&o.fleet).is_some_and(|f|f.government==owner)
                && (!live || self.domestic_yard(owner,&o.port_id) && self.naval_demand(owner,&o.port_id)
                    && !self.ledger.disputed(k) && MATERIALS.iter().all(|(g,_)|!self.ledger.disputed(&format!("{k}:{g}"))))
        })
    }
    pub(in crate::formal_bootstrap) fn series_record(&self,owner:&str,day:i64,live:bool)->bool {
        // A delivered, two-section reference hull supports a production
        // study. Actual repeat orders still require the original escort log.
        self.series_basis(owner,day,None,live) || self.navy.destroyers.iter().any(|(k,c)|{
            let Some(o)=self.navy.shipyards.get(k) else{return false;};
            o.completed && self.panel_count(c.section)==2 && c.service.delivered.is_some_and(|t|t<=day)
                && self.navy.fleets.get(&o.fleet).is_some_and(|f|f.government==owner)
                && (!live || self.domestic_yard(owner,&o.port_id) && self.escort_loads(owner,&o.port_id)
                    && !self.ledger.disputed(k) && MATERIALS.iter().all(|(g,_)|!self.ledger.disputed(&format!("{k}:{g}"))))
        })
    }
    fn series_quote(&self,id:&str,automatic:bool)->io::Result<Quote>{
        let q=self.surface_quote(id,automatic,SERIES)?;
        let f=&self.navy.fleets[id];
        let NavalStation::Port(port)=&f.station else{return Err(invalid("须在船舶合拢港下单"))};
        let owner=&f.government;
        let day=self.clock.current_day();
        if !self.series_basis(owner,day,Some(port),true) || !self.technology_known_by(owner,"convoy_escort",day)
            || self.waiting_sections(owner,port) || self.available_section(owner,port).is_some()
            || !self.escort_loads(owner,port) {return Err(invalid("本港需有分段舰实护航记录、空船台和两票在途商货"));}
        Ok(q)
    }
    fn escort_loads(&self,owner:&str,port:&str)->bool {
        let Ok(c)=catalogue() else{return false};
        let mut first=None;
        for r in c.routes.values().filter(|r|r.from_port_id==port || r.to_port_id==port) {
            if !self.passage_open(owner,&r.id){continue;}
            for l in self.transport.reserved_legs(&r.id).filter(|l|l.moving){
                if self.transport.convoy_leg(l.id,&r.id).is_none_or(|(_,_,slots)|!(1..=500).contains(&slots))
                    || !self.domestic_merchant(owner,l.id) || self.navy.convoys.values().any(|m|m.ticket==l.id){continue;}
                if first.is_some_and(|t|t!=l.id){return true;}
                first=Some(l.id);
            }
        }
        false
    }
    pub fn player_series_price(&self,id:&str)->io::Result<i64> {
        self.player_fleet_owner(id)?;
        Ok(self.series_quote(id,false)?.total)
    }
    pub fn player_order_series(&mut self,id:&str,total:i64)->io::Result<()> {
        self.player_fleet_owner(id)?;
        let q=self.series_quote(id,false)?;
        if q.total!=total{return Err(invalid("护航舰批次总价变化"));}
        self.order_surface(id,q)
    }
    pub fn can_retire_serial(&self,id:&str)->bool {
        let Ok(owner)=self.player_fleet_owner(id) else{return false};
        let f=&self.navy.fleets[id];
        self.serial_escort(id) && f.voyage.is_none() && !f.repairing && !self.navy.convoys.contains_key(id)
            && matches!(&f.station,NavalStation::Port(p) if self.domestic_yard(&owner,p))
            && self.public_works_authorized(&owner,Some(&self.player))
    }
    pub fn retire_serial_escort(&mut self,id:&str)->io::Result<()> {
        if !self.can_retire_serial(id){return Err(invalid("须在本国船厂解除护航后退役"));}
        self.navy.series_hull_mut(id).unwrap().retired=Some(self.clock.current_day());
        self.navy.ai_patrols.remove(id);
        self.navy.fleets.remove(id);
        Ok(())
    }
    pub(in crate::formal_bootstrap::navy) fn review_series(&mut self,ids:&[String],day:i64)->io::Result<()> {
        let mut considered=BTreeSet::new();
        for id in ids {
            let f=&self.navy.fleets[id];
            let owner=f.government.clone();
            let NavalStation::Port(p)=&f.station else{continue};
            if self.player_directs(&owner) || self.license_research_stopped(&owner)
                || !self.technology_known_by(&owner,SERIES.subject,day)
                || f.voyage.is_some() || f.repairing || self.navy.convoys.contains_key(id)
                || self.fiscal_standing(&owner).is_none_or(|s|s.under_pressure)
                || !self.public_works_authorized(&owner,None){continue;}
            if self.serial_escort(id){
                if f.readiness_bp<10000 && self.naval_harbour_access(&owner,p){
                    let need=f.daily_coal_milli()*(u64::from(10000-f.readiness_bp).div_ceil(250)+10);
                    self.funded_patrol_coaling(&owner,id,&catalogue()?.ports[p],need)?;
                }
                continue;
            }
            if day%7!=0 || considered.contains(&owner) || self.declared_opponent(&owner).is_none()
                || self.navy.series.iter().any(|(k,b)|b.live() && self.navy.shipyards[k].port_id==*p){continue;}
            let Ok(q)=self.series_quote(id,true) else{continue};
            considered.insert(owner);
            if let Err(e)=self.order_surface(id,q){if !is_veto(&e){return Err(e);}}
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap::navy) fn deliver_series(&mut self,key:&str) {
        let o=&self.navy.shipyards[key];
        let owner=self.navy.fleets[&o.fleet].government.clone();
        if !self.domestic_yard(&owner,&o.port_id) || self.ledger.disputed(key)
            || SERIES.materials.iter().any(|(g,_)|self.ledger.disputed(&format!("{key}:{g}"))){return;}
        let b=self.navy.series.get_mut(key).unwrap();
        for (i,r) in b.hulls.iter_mut().enumerate(){
            let id=name(key,i);
            self.navy.fleets.insert(id.clone(),NavalFleet{id,government:owner.clone(),home_port_id:o.port_id.clone(),
                station:NavalStation::Port(o.port_id.clone()),ships:hull(),integrity_bp:10000,readiness_bp:0,
                fuel_milli:0,voyage:None,repairing:false,blockade_target:None,embarked_army:None,opening_theater:String::new()});
            r.service.delivered=Some(self.clock.current_day());
        }
        self.navy.shipyards.get_mut(key).unwrap().completed=true;
    }
}
