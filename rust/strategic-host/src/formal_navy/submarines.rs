//! One contract per boat. The yard reserves the same 500 t slip as a small
//! escort, but the hull is never added to the sponsor's surface combat power.
use super::*;
#[path="ocean.rs"]
mod ocean;
#[path="track.rs"]
mod track;
#[path="subsurface_service.rs"]
mod subsurface_service;
pub(in crate::formal_bootstrap) use track::{SeaWatch,FleetFix,WaterReport};
use ocean::{DEEP,DEEP_TANK,deep_slip};
use crate::{formal_clock::MINUTES_PER_DAY as DAY, formal_ledger::{Ledger,PaymentLeg,MAX_AMOUNT},
    org_core::parliament::{Bill,is_veto}};

// Simulation rates. The game has no separate diesel commodity. As in
// thermal_power.diesel and the marine oil bunkers, one milli-unit is 1 kg.
const HULL:[(&str,i64);3]=[("steel",350_000),("machinery",8_000),("copper",3_000)];
const OIL:&str="crude_petroleum";
const BURN:i64=500;
const TANK:i64=12*BURN;
const DAYS:i64=60;
fn slip()->ShipComposition {ShipComposition{escorts:1,..Default::default()}}

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Purchase {
    pub(super) batch:String,
    pub(super) minute:i64,
    market:String,
    prices:Vec<i64>,
}

pub(super) struct Offer {
    unit:String,
    center:String,
    market:String,
    costs:Vec<i64>,
    pub(super) total:i64,
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Patrol {
    #[serde(default,skip_serializing_if="Option::is_none")]
    wake:Option<track::Wake>,
    edge:String,
    zone:String,
    departed:i64,
    automatic:bool,
    returning:bool,
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Boat {
    #[serde(default)]
    pub(super) service:adoption::Service,
    #[serde(default,skip_serializing_if="Option::is_none")]
    first_service:Option<subsurface_service::Completed>,
    build:Purchase,
    #[serde(default)]
    pub(super) ocean:bool,
    #[serde(default,skip_serializing_if="Option::is_none")]
    expedition:Option<ocean::Expedition>,
    fill:Option<Purchase>,
    fuel:i64,
    loaded:i64,
    readiness:u16,
    patrol:Option<Patrol>,
    last_interception:Option<(i64,u64)>,
}

impl InitialWorld {
    pub(super) fn yard_offer(&self,owner:&str,port:&str,lots:&[(&str,i64)],auto:bool)->io::Result<Offer> {
        if !self.public_works_authorized(owner,(!auto).then_some(self.player.as_str()))
            || !self.domestic_yard(owner,port) || self.military_pay_overdue(owner)
            || auto && (self.player_directs(owner) || self.license_research_stopped(owner)
                || self.fiscal_standing(owner).is_some_and(|s|s.under_pressure))
        {return Err(invalid("缺少船坞、财政或军事授权"));}
        let p=&catalogue()?.ports[port];
        let unit=self.market_unit_at(&p.transport_node_id).unwrap_or(&p.market_unit).to_owned();
        let center=self.stock_center(&unit,&p.transport_node_id);
        let market=self.macro_economy.markets().get(&unit).ok_or_else(||invalid("无港市"))?.id.clone();
        let mut costs=Vec::new();
        let mut total=0i64;
        for &(g,n) in lots {
            let price=self.macro_economy.construction_input_quote(&unit,&center,g,n)?;
            total=total.checked_add(price).filter(|v|price>0 && *v<=MAX_AMOUNT).ok_or_else(||invalid("无效报价"))?;
            costs.push(price);
        }
        let payer=self.ledger.default_account(owner).ok_or_else(||invalid("缺少国库账户"))?;
        let net=i128::from(self.discretionary_cash(owner))-i128::from(self.wages.unpaid_for(payer.account_id));
        if i128::from(total)>net/if auto{10}else{1} || payer.available<total
            || self.ledger.room_for_receipt(&Ledger::market_account_id(&market)).unwrap_or(MAX_AMOUNT)<total
            || self.macro_economy.local.get(&center).is_none_or(|m|m.receipts_due>MAX_AMOUNT-total)
        {return Err(invalid("海军预算或港市收款额度不足"));}
        Ok(Offer{unit,center,market,costs,total})
    }

    pub(super) fn pay_yard(&mut self,owner:&str,prefix:&str,lots:&[(&str,i64)],q:Offer)->io::Result<Purchase> {
        let minute=self.clock.snapshot().total_minutes;
        let batch=(0u64..).map(|n|format!("{prefix}:{minute}:{n}")).find(|key|
            !self.navy.shipyards.contains_key(key) && !self.ledger.has_payment_batch(key)
            && !self.ledger.retired_order(key) && lots.iter().all(|(g,_)|self.ledger.payment(&format!("{key}:{g}")).is_none()))
            .ok_or_else(||invalid("无可用海军订单号"))?;
        let payer=self.ledger.treasury_account(owner)?;
        let seller=Ledger::market_account_id(&q.market);
        let ids:Vec<_>=lots.iter().map(|(g,_)|format!("{batch}:{g}")).collect();
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&q.unit,&q.center,lots,|prices|{
            if prices!=q.costs.as_slice(){return Err(invalid("海军物料报价已变"));}
            let legs:Vec<_>=lots.iter().enumerate().map(|(i,(g,_))|PaymentLeg{
                id:&ids[i],from:&payer,to:&seller,amount:prices[i],kind:"goods",reference:g
            }).collect();
            ledger.with_market_seller(&q.market,|l|l.batch_payment(&batch,&legs,minute,&BTreeMap::new()))
        })?;
        Ok(Purchase{batch,minute,market:q.market,prices:q.costs})
    }

    pub(super) fn paid_yard(&self,owner:&str,p:&Purchase,prefix:&str,lots:&[(&str,i64)])->bool {
        let Some(payer)=self.ledger.default_account(owner) else {return false};
        let seller=Ledger::market_account_id(&p.market);
        (0..=self.clock.snapshot().total_minutes).contains(&p.minute)
            && p.batch.strip_prefix(&format!("{prefix}:{}:",p.minute)).is_some_and(|v|v.parse::<u64>().is_ok())
            && p.prices.len()==lots.len() && self.ledger.has_payment_batch(&p.batch)
            && lots.iter().enumerate().all(|(i,(g,_))|{
                let id=format!("{}:{g}",p.batch);
                p.prices[i]>0 && self.ledger.payment_minute(&id)==Some(p.minute)
                    && self.ledger.has_payment(&id,payer.account_id,&seller,p.prices[i],"goods",g)
            })
    }

    pub(super) fn submarine_receipts(&self)->impl Iterator<Item=String>+'_ {
        self.navy.submarines.values().flat_map(|b|HULL.map(|(g,_)|format!("{}:{g}",b.build.batch))
            .into_iter().chain(b.fill.as_ref().map(|p|format!("{}:{OIL}",p.batch)))
            .chain(b.first_service.as_ref().map(|s|format!("{}:{OIL}",s.bunker.batch))))
    }

    fn boat_offer(&self,id:&str,auto:bool,ocean:bool)->io::Result<Offer> {
        if self.serial_escort(id){return Err(invalid("批量护航舰只接受护航任务"));}
        let f=self.navy.fleets.get(id).ok_or_else(||invalid("无订造舰队"))?;
        let NavalStation::Port(port)=&f.station else{return Err(invalid("须驻港订造"))};
        let day=self.clock.current_day();
        if f.voyage.is_some() || f.embarked_army.is_some() || f.repairing || self.navy.convoys.contains_key(id)
            || !["compression_ignition","coastal_submarines"].into_iter().all(|t|self.technology_known_by(&f.government,t,day))
            || ocean && !["ocean_submarines","naval_wireless"].into_iter().all(|t|self.technology_known_by(&f.government,t,day))
            || self.yard_occupied(port) || self.navy.shipyards.values().any(|o|o.port_id==*port && !o.completed)
        {return Err(invalid("缺少压燃机、潜艇技术或空闲船坞"));}
        self.yard_offer(&f.government,port,if ocean{&DEEP}else{&HULL},auto)
    }

    pub fn player_submarine_price(&self,id:&str)->io::Result<i64>{
        self.player_fleet_owner(id)?;
        Ok(self.boat_offer(id,false,false)?.total)
    }

    pub fn order_player_submarine(&mut self,id:&str,price:i64)->io::Result<()>{
        self.player_fleet_owner(id)?;
        let q=self.boat_offer(id,false,false)?;
        if q.total!=price{return Err(invalid("潜艇报价已变"));}
        self.build_submarine(id,q,false)
    }

    pub fn player_ocean_price(&self,id:&str)->io::Result<i64>{
        self.player_fleet_owner(id)?;
        Ok(self.boat_offer(id,false,true)?.total)
    }

    pub fn order_player_ocean_boat(&mut self,id:&str,price:i64)->io::Result<()>{
        self.player_fleet_owner(id)?;
        let q=self.boat_offer(id,false,true)?;
        if q.total!=price{return Err(invalid("远洋艇报价已变"));}
        self.build_submarine(id,q,true)
    }

    fn build_submarine(&mut self,id:&str,q:Offer,ocean:bool)->io::Result<()> {
        let f=&self.navy.fleets[id];
        let NavalStation::Port(port)=f.station.clone() else{return Err(invalid("已离港"))};
        let owner=f.government.clone();
        let (ships,days,prefix,lots)=if ocean{(deep_slip(),2*DAYS,"ocean",&DEEP)}else{(slip(),DAYS,"ss",&HULL)};
        self.review_budget_bill(&owner,Bill::Navy(ships.tonnage()))?;
        let build=self.pay_yard(&owner,prefix,lots,q)?;
        let key=build.batch.clone();
        self.navy.shipyards.insert(key.clone(),ShipyardOrder{id:key.clone(),fleet:id.into(),port_id:port,
            ships,completes_day:self.clock.current_day()+days,completed:false});
        self.navy.submarines.insert(key,Boat{build,ocean,service:Default::default(),first_service:None,expedition:None,fill:None,fuel:0,loaded:0,readiness:0,patrol:None,last_interception:None});
        Ok(())
    }

    pub(super) fn deliver_submarine(&mut self,key:&str){
        let o=&self.navy.shipyards[key];
        if self.domestic_yard(&self.navy.fleets[&o.fleet].government,&o.port_id){
            self.navy.shipyards.get_mut(key).unwrap().completed=true;
            self.navy.submarines.get_mut(key).unwrap().service.delivered=Some(self.clock.current_day());
        }
    }

    fn boat_owner(&self,key:&str)->io::Result<(&str,&str)> {
        let o=self.navy.shipyards.get(key).filter(|o|o.completed && self.navy.submarines.contains_key(key))
            .ok_or_else(||invalid("潜艇尚未交付"))?;
        Ok((&self.navy.fleets.get(&o.fleet).ok_or_else(||invalid("潜艇缺所属舰队"))?.government,&o.port_id))
    }
    pub(in crate::formal_bootstrap) fn ocean_motors(&self)->impl Iterator<Item=&str> {
        self.navy.submarines.iter().filter(|(_,b)|b.ocean && b.service.sailed.is_some()).map(|(k,_)|k.as_str())
    }
    pub(in crate::formal_bootstrap) fn ocean_motor_note(&self,key:&str)->Option<(&str,&str,i64,i64)>{
        let b=self.navy.submarines.get(key).filter(|b|b.ocean)?;
        let (gov,port)=self.boat_owner(key).ok()?;
        Some((gov,port,b.service.delivered?,b.service.sailed?))
    }
    pub(in crate::formal_bootstrap) fn ocean_motor_yard(&self,key:&str,docked:bool)
        ->Option<(String,String,String,String,crate::administrative::AdminId)>{
        let (gov,port,_,_)=self.ocean_motor_note(key)?;
        let b=&self.navy.submarines[key];
        let p=catalogue().ok()?.ports.get(port)?;
        let d=self.naval_port_district(p)?;
        if !self.domestic_yard(gov,port) || self.jurisdiction_controller(d)!=Some(gov)
            || docked && (b.expedition.is_some() || self.yard_occupied(port)
                || self.navy.shipyards.values().any(|o|o.port_id==port && !o.completed)){return None;}
        let unit=self.market_unit_at(&p.transport_node_id).unwrap_or(&p.market_unit).to_owned();
        let center=self.stock_center(&unit,&p.transport_node_id);
        Some((gov.into(),port.into(),unit,center,d))
    }

    fn oil_offer(&self,key:&str,auto:bool)->io::Result<Offer> {
        let (owner,port)=self.boat_owner(key)?;
        let b=&self.navy.submarines[key];
        if b.patrol.is_some() || b.expedition.is_some() || b.fuel>=b.tank() {return Err(invalid("未归港或已满油"));}
        self.yard_offer(owner,port,&[(OIL,b.tank()-b.fuel)],auto)
    }

    pub fn player_oil_price(&self,key:&str)->io::Result<i64>{
        let (owner,_)=self.boat_owner(key)?;
        if !self.player_commands_government(owner){return Err(invalid("无权补油"));}
        Ok(self.oil_offer(key,false)?.total)
    }

    pub fn bunker_player_submarine(&mut self,key:&str,price:i64)->io::Result<()>{
        if self.player_oil_price(key)?!=price{return Err(invalid("油价已变"));}
        let q=self.oil_offer(key,false)?;
        self.load_oil(key,q)
    }

    fn load_oil(&mut self,key:&str,q:Offer)->io::Result<()>{
        let owner=self.boat_owner(key)?.0.to_owned();
        let loaded=self.navy.submarines[key].tank()-self.navy.submarines[key].fuel;
        let fill=self.pay_yard(&owner,&format!("bunker:{key}"),&[(OIL,loaded)],q)?;
        self.log_boat_bunker(key,&owner,&fill.market,&fill.batch,fill.minute);
        let b=self.navy.submarines.get_mut(key).unwrap();
        b.fill=Some(fill);
        b.loaded=loaded;
        b.fuel=b.tank();
        Ok(())
    }

    pub(super) fn coastal_zone(&self,port:&str,edge:&str)->Option<&'static str> {
        let c=catalogue().ok()?;
        let r=c.routes.get(edge)?;
        if r.from_port_id!=port && r.to_port_id!=port {return None;}
        let p=c.ports.get(port)?;
        let point=p.lon_lat.or_else(||self.transport.network().node_coordinates(&p.transport_node_id))?;
        self.nearest_sea_zone(edge,point)
    }

    pub(super) fn nearest_sea_zone(&self,edge:&str,point:[f64;2])->Option<&'static str>{
        let c=catalogue().ok()?;
        c.routes.get(edge)?.sea_zones.iter().filter(|z|self.naval_zone_open(z)).filter_map(|z|{
            let km=crate::transport::map_data::distance_km(point,c.zones.get(z)?.lon_lat);
            Some((km,z.as_str()))
        }).min_by(|(a,_),(b,_)|a.total_cmp(b)).map(|(_,z)|z)
    }

    fn recorded_zone(&self,port:&str,p:&Patrol)->bool {
        let Some(r)=catalogue().ok().and_then(|c|c.routes.get(&p.edge)) else{return false};
        let old=if r.from_port_id==port {r.sea_zones.first()} else if r.to_port_id==port {r.sea_zones.last()} else{return false};
        self.naval_zone_open(&p.zone) && (old==Some(&p.zone) || self.coastal_zone(port,&p.edge)==Some(p.zone.as_str()))
    }

    pub(in crate::formal_bootstrap) fn is_coastal_contract(&self,id:&str)->bool {
        self.navy.submarines.get(id).is_some_and(|b|!b.ocean)
    }

    pub(in crate::formal_bootstrap) fn hostile_sailing(&self,owner:&str,id:u64)->bool {
        let Some(plan)=self.transport.plan(id) else{return false};
        self.administrative_opening.station_district(self.transport.network(),plan.naval_origin())
            .and_then(|d|self.jurisdiction_controller(d)).is_some_and(|enemy|self.naval_war(owner,enemy))
    }

    fn coastal_orders(&self,key:&str,auto:bool)->Vec<(String,String)> {
        let Ok((owner,port))=self.boat_owner(key) else{return vec![]};
        let b=&self.navy.submarines[key];
        if b.ocean || b.patrol.is_some() || b.fuel<3*BURN || b.readiness<5000 || !self.domestic_yard(owner,port)
            || self.declared_opponent(owner).is_none()
            || !self.public_works_authorized(owner,(!auto).then_some(self.player.as_str()))
            || auto && (self.player_directs(owner) || self.license_research_stopped(owner))
        {return vec![];}
        let Ok(c)=catalogue() else{return vec![]};
        c.routes.keys().filter_map(|edge|{
            let z=self.coastal_zone(port,edge)?;
            (self.passage_open(owner,edge) && self.watch_option(owner,port,edge,auto).is_some())
                .then(||(edge.clone(),z.into()))
        }).collect()
    }

    pub fn player_coastal_orders(&self,key:&str)->Vec<(String,String)> {
        if !self.boat_owner(key).is_ok_and(|(owner,_)|self.player_commands_government(owner)){return vec![];}
        self.coastal_orders(key,false)
    }

    pub fn order_player_coastal_patrol(&mut self,key:&str,route:&str)->io::Result<()> {
        let (edge,zone)=self.player_coastal_orders(key).into_iter().find(|(e,_)|e==route)
            .ok_or_else(||invalid("潜艇战备、航路或军令已变"))?;
        let (owner,port)=self.boat_owner(key)?;
        let wake=self.watch_option(owner,port,&edge,false).ok_or_else(||invalid("本日无法抵达巡逻点"))?;
        self.navy.submarines.get_mut(key).unwrap().patrol=Some(Patrol{edge,zone,wake,
            departed:self.clock.current_day(),automatic:false,returning:false});
        Ok(())
    }

    pub fn fleet_submarines(&self,id:&str)->Vec<(String,String,i64,u16,Option<String>,Option<(i64,u64)>)>{
        if self.player_fleet_owner(id).is_err(){return vec![];}
        self.navy.submarines.iter().filter_map(|(key,b)|{
            let o=&self.navy.shipyards[key];
            (o.completed && o.fleet==id).then(||(key.clone(),o.port_id.clone(),b.fuel,b.readiness,
                b.patrol.as_ref().map(|p|p.edge.clone()).or_else(||b.expedition.as_ref().map(|e|e.edge().to_owned())),b.last_interception))
        }).collect()
    }

    // One submerged search shift after the outward passage. A merchant
    // must be sailing, in the coastal window and dispatched by a belligerent.
    fn search_coast(&mut self,key:&str,day:i64)->io::Result<()> {
        let (owner,port)=self.boat_owner(key)?;
        let node=catalogue()?.ports[port].transport_node_id.clone();
        let b=&self.navy.submarines[key];
        let p=b.patrol.as_ref().unwrap();
        let edge=p.edge.clone();
        let returning=p.returning;
        let elapsed=day-p.departed;
        if elapsed<=0 {return Ok(());}
        let access=self.naval_harbour_access(owner,port) && self.passage_open(owner,&edge);
        if returning {
            if access && b.fuel>=BURN && p.wake.as_ref().is_none_or(track::Wake::back) {
                let departed=p.departed;
                let b=self.navy.submarines.get_mut(key).unwrap();
                b.fuel-=BURN;
                b.patrol=None;
                // Coastal sailed is set only on a completed search shift.
                let searched=b.service.sailed.filter(|&d|d==departed+1);
                b.record_return(&self.navy.shipyards[key],departed,searched,day);
                self.accept_naval_return(key);
            }
            return Ok(());
        }
        let authorized=access && self.naval_segment_open(owner,&edge)
            && self.public_works_authorized(owner,(!p.automatic).then_some(self.player.as_str()))
            && (!p.automatic || !self.license_research_stopped(owner));
        let target=if p.wake.is_none() && authorized && elapsed==1 && b.fuel>=2*BURN {
            self.transport.reserved_legs(&edge).filter(|l|l.moving).find_map(|l|{
                (self.transport.coastal_contact_at(l.id,&edge,&node,self.transport.migration_clock())
                    && self.hostile_sailing(owner,l.id)).then_some(l.id)
            })
        }else{None};
        let search=target.and_then(|ticket|Some((ticket,owner.to_owned(),self.coastal_zone(port,&edge)?)));
        let departure=p.departed;
        let observed=p.wake.as_ref().and_then(track::Wake::contact);
        let searched=elapsed==1 && (observed.is_some() || authorized && p.wake.as_ref().is_none_or(track::Wake::posted));
        if searched {self.log_coastal_search(key,&edge,departure,target.or(observed));}
        let b=self.navy.submarines.get_mut(key).unwrap();
        b.fuel-=BURN;
        if searched {b.service.sailed=Some(day);}
        b.readiness=b.readiness.saturating_sub(1000);
        b.patrol.as_mut().unwrap().returning=true;
        if let Some((ticket,attacker,zone))=search {
            if self.screen_submarine(&attacker,ticket,&edge,zone,day) {return Ok(());}
            if self.transport.intercept_coastal_merchant(ticket,&edge,&node) {
                self.navy.submarines.get_mut(key).unwrap().last_interception=Some((day,ticket));
                self.retire_convoys();
            }
        }
        Ok(())
    }

    pub(super) fn advance_submarines(&mut self,day:i64,ids:&[String])->io::Result<()> {
        let keys:Vec<_>=self.navy.submarines.keys().filter(|k|self.navy.shipyards[*k].completed).cloned().collect();
        for key in keys {
            if self.navy.submarines[&key].expedition.is_some(){self.advance_expedition(&key,day)?;continue;}
            if self.navy.submarines[&key].patrol.is_some(){self.search_coast(&key,day)?;continue;}
            let (owner,port)=self.boat_owner(&key)?;
            if !self.domestic_yard(owner,port){continue;}
            let auto=!self.player_directs(owner) && !self.license_research_stopped(owner)
                && self.declared_opponent(owner).is_some() && (self.navy.submarines[&key].ocean || self.naval_demand(owner,port))
                && !self.fiscal_standing(owner).is_some_and(|s|s.under_pressure);
            let ocean=self.navy.submarines[&key].ocean;
            if auto && self.navy.submarines[&key].fuel<(if ocean{DEEP_TANK}else{3*BURN})
                && (!ocean || self.ocean_refuel_needed(&key)) {
                if let Ok(q)=self.oil_offer(&key,true){self.load_oil(&key,q)?;}
            }
            if auto && ocean && self.send_ocean_boat(&key){continue;}
            if let Some((edge,zone))=auto.then(||self.coastal_orders(&key,true)).into_iter().flatten().next(){
                let (owner,port)=self.boat_owner(&key)?;
                let Some(wake)=self.watch_option(owner,port,&edge,true) else{continue;};
                self.navy.submarines.get_mut(&key).unwrap().patrol=Some(Patrol{edge,zone,wake,departed:day,automatic:true,returning:false});
                continue;
            }
            let b=self.navy.submarines.get_mut(&key).unwrap();
            if b.fuel>=b.daily() && b.readiness<10000 {
                b.fuel-=b.daily();
                b.readiness+=250;
            }
        }
        if day.rem_euclid(7)!=3{return Ok(());}
        let mut reviewed=BTreeSet::new();
        for id in ids {
            let f=&self.navy.fleets[id];
            let owner=&f.government;
            let NavalStation::Port(port)=&f.station else {continue};
            if self.player_directs(owner) || reviewed.contains(owner) || self.declared_opponent(owner).is_none()
                || !self.technology_known_by(owner,"coastal_submarines",day)
            {continue;}
            for ocean in [true,false] {
                if self.navy.submarines.iter().any(|(k,b)|b.ocean==ocean && self.navy.shipyards[k].port_id==*port
                    && self.navy.fleets[&self.navy.shipyards[k].fleet].government==*owner) {continue;}
                let Ok(q)=self.boat_offer(id,true,ocean) else {continue};
                if ocean && !self.ocean_demand(owner,Some(port)) || !ocean && !self.naval_demand(owner,port)
                    || self.yard_offer(owner,port,&[(OIL,if ocean{DEEP_TANK}else{TANK})],true).is_err()
                {continue;}
                reviewed.insert(owner.clone());
                let sponsor=id.clone();
                if let Err(e)=self.build_submarine(&sponsor,q,ocean){if !is_veto(&e){return Err(e);}}
                break;
            }
        }
        Ok(())
    }

    pub(super) fn validate_submarines(&self)->io::Result<()> {
        let day=self.clock.current_day();
        for (key,b) in &self.navy.submarines {
            let o=self.navy.shipyards.get(key).ok_or_else(||invalid("潜艇缺订单"))?;
            let owner=&self.navy.fleets.get(&o.fleet).ok_or_else(||invalid("潜艇缺所属舰队"))?.government;
            let start=b.build.minute/DAY;
            let (ships,days,prefix,lots)=if b.ocean{(deep_slip(),2*DAYS,"ocean",&DEEP)}else{(slip(),DAYS,"ss",&HULL)};
            if key!=&b.build.batch || !self.paid_yard(owner,&b.build,prefix,lots)
                || !b.service.valid(o,day,false) || b.service.sailed.is_some() && b.fill.is_none()
                || b.first_service.as_ref().is_some_and(|s|!s.valid(b,o,day)
                    || !self.paid_yard(owner,&s.bunker,&format!("bunker:{key}"),&[(OIL,s.loaded)]))
                || b.ocean && (b.patrol.is_some() || !["ocean_submarines","naval_wireless"].into_iter().all(|t|self.technology_known_by(owner,t,start)))
                || !self.valid_expedition(o,b)
                || !["compression_ignition","coastal_submarines"].into_iter().all(|t|self.technology_known_by(owner,t,start))
                || o.ships!=ships || o.completes_day!=start+days || o.completed && o.completes_day>day
                || !(0..=b.tank()).contains(&b.fuel) || b.fuel%b.daily()!=0 || b.readiness>10000 || b.readiness%250!=0
                || i64::from(b.readiness/250)>(day-o.completes_day).max(0)+1
                || match &b.fill {
                    None=>b.fuel!=0 || b.loaded!=0 || b.readiness!=0 || b.patrol.is_some() || b.last_interception.is_some(),
                    Some(p)=>!o.completed || !(b.daily()..=b.tank()).contains(&b.loaded) || b.loaded%b.daily()!=0
                        || p.minute/DAY<o.completes_day || !self.paid_yard(owner,p,&format!("bunker:{key}"),&[(OIL,b.loaded)]),
                }
                || b.last_interception.is_some_and(|(d,t)|d<=o.completes_day || d>day || t==0)
                || b.patrol.as_ref().is_some_and(|p|p.departed<o.completes_day || p.departed>day
                    || p.returning && (p.departed>=day || b.fuel<BURN || b.readiness<4000)
                    || !p.returning && (p.departed!=day || b.fuel<3*BURN || b.readiness<5000)
                    || p.wake.as_ref().is_some_and(|w|!w.valid(self,key,p,&o.port_id))
                    || !self.recorded_zone(&o.port_id,p))
            {return Err(invalid("潜艇订单、补油凭证、战备或巡逻记录无效"));}
        }
        Ok(())
    }
}
