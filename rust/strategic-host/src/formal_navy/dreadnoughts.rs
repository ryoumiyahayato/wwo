// Same hull, tonnage, bunker burn and dock calendar as one existing battleship.
// The opening station proves a berth for that hull. It says nothing about depth.
use super::*;
use crate::formal_bootstrap::navy::submarines::{Offer,Purchase};

pub(super) const BB:Design=Design{
    subject:"dreadnoughts",code:"bb",prefix:"fleet:dreadnought:",
    materials:[("steel",8_400_000),("coal",2_400_000),("machinery",120_000)],
    days:360,ships:||ShipComposition{battleships:1,..Default::default()},
};
// One unit of the game's mixed ammunition equivalent (22 t), in four issues.
const MAGAZINE:[(&str,i64);1]=[("ammunition",1000)];
const ISSUES:usize=4;
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Magazine {
    purchase:Purchase,
    port:String,
    fired:Vec<(i64,String,String,u16,u16)>,
}

pub(super) fn capital_berth(port:&str)->bool {
    catalogue().is_ok_and(|c|c.ports.get(port).is_some_and(|p|p.dockyard)
        && c.fleets.iter().any(|f|f.ships.battleships>0 && f.voyage.is_none()
            && matches!(&f.station,NavalStation::Port(p) if p==port)))
}

impl InitialWorld {
    pub fn commissioned_dreadnought(&self,id:&str)->bool {
        id.strip_prefix(BB.prefix).is_some_and(|k|self.navy.dreadnoughts.contains_key(k)
            && self.navy.shipyards.get(k).is_some_and(|o|o.completed))
    }
    pub fn capital_port(&self,port:&str)->bool { capital_berth(port) }
    pub(in crate::formal_bootstrap::navy) fn capital_lane(&self,edge:&str)->bool {
        catalogue().is_ok_and(|c|c.routes.get(edge).is_some_and(|r|
            capital_berth(&r.from_port_id) && capital_berth(&r.to_port_id)))
    }
    pub(in crate::formal_bootstrap::navy) fn capital_passage(&self,v:&FleetVoyage)->bool {
        !v.route_ids.is_empty() && v.route_ids.iter().all(|e|self.capital_lane(e))
            && match &v.destination {
                NavalStation::Port(p)=>capital_berth(p),
                NavalStation::Sea{route_id,..}=>self.capital_lane(route_id),
            }
    }
    pub(super) fn capital_need(&self,owner:&str,port:&str)->bool {
        self.declared_opponent(owner).is_some() && self.capital_school(owner,port)
    }
    pub(super) fn capital_school(&self,owner:&str,port:&str)->bool {
        if !capital_berth(port) || !self.domestic_yard(owner,port)
            || !self.naval_demand(owner,port) {return false;}
        catalogue().is_ok_and(|c|c.routes.values().any(|r|
            (r.from_port_id==port || r.to_port_id==port) && self.capital_lane(&r.id)
            && self.passage_open(owner,&r.id) && self.transport.network().segment(&r.id).is_some_and(|e|
                !e.prototype_only && i64::from(e.profile.travel_minutes)<=28*MINUTES_PER_DAY)))
    }
    pub(in crate::formal_bootstrap::navy) fn capital_training_record(&self,owner:&str,day:i64,live:bool)->bool{
        self.navy.dreadnoughts.iter().any(|(key,c)|{
            let Some(o)=self.navy.shipyards.get(key) else{return false;};
            o.completed && c.service.delivered.is_some_and(|d|d<=day)
                && self.navy.fleets.get(&o.fleet).is_some_and(|f|f.government==owner)
                && (!live || self.capital_school(owner,&o.port_id) && !self.ledger.disputed(key)
                    && BB.materials.iter().all(|(g,_)|!self.ledger.disputed(&format!("{key}:{g}")))
                    && self.navy.fleets.get(&format!("{}{key}",BB.prefix)).is_some_and(|f|
                        f.government==owner && f.readiness_bp>=10000 && f.integrity_bp>0 && f.voyage.is_none()
                        && !f.repairing && matches!(&f.station,NavalStation::Port(p) if *p==o.port_id)))
        })
    }

    pub fn player_dreadnought_price(&self,id:&str)->io::Result<i64> {
        self.player_fleet_owner(id)?;
        Ok(self.surface_quote(id,false,BB)?.total)
    }
    pub fn order_player_dreadnought(&mut self,id:&str,price:i64)->io::Result<()> {
        self.player_fleet_owner(id)?;
        let q=self.surface_quote(id,false,BB)?;
        if q.total!=price {return Err(invalid("无畏舰报价已变化"));}
        self.order_surface(id,q)
    }
    fn magazine_offer(&self,id:&str,auto:bool)->io::Result<Offer> {
        let f=self.navy.fleets.get(id).ok_or_else(||invalid("舰队不存在"))?;
        let NavalStation::Port(port)=&f.station else{return Err(invalid("主炮装弹须驻港"))};
        if !self.commissioned_dreadnought(id) || !capital_berth(port) || f.voyage.is_some()
            || f.repairing || f.embarked_army.is_some() || f.integrity_bp==0
            || self.navy.dreadnoughts[&id[BB.prefix.len()..]].magazines.last()
                .is_some_and(|m|m.fired.len()<ISSUES || self.ledger.disputed(&format!("{}:ammunition",m.purchase.batch)))
        {return Err(invalid("须无畏舰空弹库和已有战列舰泊位"));}
        self.yard_offer(&f.government,port,&MAGAZINE,auto)
    }
    pub fn player_magazine_price(&self,id:&str)->io::Result<i64> {
        self.player_fleet_owner(id)?;
        Ok(self.magazine_offer(id,false)?.total)
    }
    pub fn load_player_magazine(&mut self,id:&str,price:i64)->io::Result<()> {
        self.player_fleet_owner(id)?;
        let q=self.magazine_offer(id,false)?;
        if q.total!=price {return Err(invalid("主炮弹药报价已变化"));}
        self.load_magazine(id,q)
    }
    fn load_magazine(&mut self,id:&str,q:Offer)->io::Result<()> {
        let f=&self.navy.fleets[id];
        let owner=f.government.clone();
        let NavalStation::Port(port)=f.station.clone() else{return Err(invalid("无畏舰已离港"))};
        self.review_budget_bill(&owner,Bill::Navy(f.ships.tonnage()))?;
        let purchase=self.pay_yard(&owner,&format!("magazine:{id}"),&MAGAZINE,q)?;
        self.navy.dreadnoughts.get_mut(&id[BB.prefix.len()..]).unwrap().magazines
            .push(Magazine{purchase,port,fired:Vec::new()});
        Ok(())
    }
    pub fn capital_issues(&self,id:&str)->usize {
        id.strip_prefix(BB.prefix).and_then(|k|self.navy.dreadnoughts.get(k))
            .and_then(|c|c.magazines.last()).map_or(0,|m|ISSUES.saturating_sub(m.fired.len()))
    }

    // Simultaneous combat supplies both powers before any damage is applied.
    // One controlled salvo per day, only against enemy battle lines.
    pub(in crate::formal_bootstrap::navy) fn capital_salvo(&mut self,id:&str,enemy:&str,day:i64,damage:u16)->u16 {
        let Some(k)=id.strip_prefix(BB.prefix) else{return damage};
        let Some(c)=self.navy.dreadnoughts.get(k) else{return damage};
        let Some(m)=c.magazines.last() else{return damage};
        let f=&self.navy.fleets[id];
        let NavalStation::Sea{zone,..}=&f.station else{return damage};
        if f.integrity_bp<5000 || f.readiness_bp<7500 || self.navy.fleets[enemy].ships.battleships==0
            || m.fired.len()>=ISSUES || m.fired.last().is_some_and(|s|s.0>=day) || damage>=4000
            || self.ledger.disputed(&format!("{}:ammunition",m.purchase.batch)) {return damage;}
        let concentrated=(damage+damage/5).min(4000);
        self.navy.dreadnoughts.get_mut(k).unwrap().magazines.last_mut().unwrap().fired
            .push((day,enemy.into(),zone.clone(),damage,concentrated));
        concentrated
    }

    pub(super) fn capital_receipts(&self)->impl Iterator<Item=String>+'_ {
        self.navy.dreadnoughts.iter().flat_map(|(k,c)|BB.materials.map(|(g,_)|format!("{k}:{g}"))
            .into_iter().chain(c.magazines.iter().map(|m|format!("{}:ammunition",m.purchase.batch))))
    }
    pub(super) fn valid_capital(&self,key:&str,c:&Commission,o:&ShipyardOrder,owner:&str)->bool {
        let id=format!("{}{key}",BB.prefix);
        if !capital_berth(&o.port_id) || o.completed!=c.service.delivered.is_some() || c.service.escort.is_some()
            || self.navy.fleets.get(&id).is_some_and(|f|f.fuel_milli>60*f.daily_coal_milli()
                || f.voyage.as_ref().is_some_and(|v|!self.capital_passage(v))
                || match &f.station {
                    NavalStation::Port(p)=>!capital_berth(p),
                    NavalStation::Sea{route_id,..}=>!self.capital_lane(route_id),
                }) {return false;}
        c.magazines.windows(2).all(|pair|pair[0].fired.len()==ISSUES
            && pair[0].fired[ISSUES-1].0<pair[1].purchase.minute/MINUTES_PER_DAY)
            && c.magazines.iter().all(|m|{
                let day=m.purchase.minute/MINUTES_PER_DAY;
                c.service.delivered.is_some_and(|d|d<=day) && capital_berth(&m.port)
                    && self.paid_yard(owner,&m.purchase,&format!("magazine:{id}"),&MAGAZINE)
                    && m.fired.len()<=ISSUES && m.fired.windows(2).all(|pair|pair[0].0<pair[1].0)
                    && m.fired.iter().all(|(d,e,z,base,hit)|*d>day && *d<=self.clock.current_day()
                        && (100..4000).contains(base) && *hit==(*base+*base/5).min(4000)
                        && self.navy.fleets.get(e).is_some_and(|f|f.government!=owner && f.ships.battleships>0)
                        && catalogue().is_ok_and(|book|book.zones.contains_key(z)))
            })
    }
}

impl InitialWorld {
    pub(super) fn capital_study(&self,owner:&str)->bool {
        if self.technology_known_by(owner,BB.subject,self.clock.current_day()) {return false;}
        self.navy.fleets.values().filter(|f|f.government==owner && f.voyage.is_none()
            && !f.repairing && f.embarked_army.is_none() && !self.navy.convoys.contains_key(&f.id))
            .any(|f|matches!(&f.station,NavalStation::Port(p) if self.capital_school(owner,p)))
    }
    pub(in crate::formal_bootstrap::navy) fn review_capital_ships(&mut self,day:i64,ids:&[String])->io::Result<()> {
        let mut ordered=BTreeSet::new();
        for id in ids {
            let f=&self.navy.fleets[id];
            let NavalStation::Port(port)=&f.station else{continue};
            if f.voyage.is_some() || f.repairing || f.embarked_army.is_some() || self.navy.convoys.contains_key(id)
                || self.player_directs(&f.government) || !self.technology_known_by(&f.government,BB.subject,day)
                || !self.public_works_authorized(&f.government,None) || !capital_berth(port)
                || self.fiscal_standing(&f.government).is_some_and(|s|s.under_pressure) {continue;}
            let owner=f.government.clone();
            if self.commissioned_dreadnought(id) {
                if f.readiness_bp<10000 && self.naval_harbour_access(&owner,port) {
                    let need=f.daily_coal_milli()*(u64::from(10000-f.readiness_bp).div_ceil(250)+10);
                    let port=port.clone();
                    self.funded_patrol_coaling(&owner,id,&catalogue()?.ports[&port],need)?;
                }
                if day.rem_euclid(7)==4 && self.declared_opponent(&owner).is_some() {
                    if let Ok(q)=self.magazine_offer(id,true) {
                        if let Err(e)=self.load_magazine(id,q) {if !is_veto(&e){return Err(e);}}
                    }
                }
                continue;
            }
            if day.rem_euclid(7)!=4 || ordered.contains(&owner) || self.license_research_stopped(&owner)
                || self.navy.dreadnoughts.keys().any(|k|self.navy.shipyards[k].port_id==*port
                    && self.navy.fleets[&self.navy.shipyards[k].fleet].government==owner)
                || !self.capital_need(&owner,port) {continue;}
            let Ok(q)=self.surface_quote(id,true,BB) else {continue};
            ordered.insert(owner);
            if let Err(e)=self.order_surface(id,q) {if !is_veto(&e){return Err(e);}}
        }
        Ok(())
    }
}
