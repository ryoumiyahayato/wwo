// One paid runner per emergency. A game shift allows eight hours at
// 8 km/h, including the return. The army continues its original march.
use super::*;
#[path="radio.rs"]
mod radio;

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Orders {
    #[serde(skip_serializing_if="radio::Radio::empty")]
    radio:radio::Radio,
    origins:BTreeMap<String,(String,MilitaryCell)>,
    permits:BTreeMap<String,Request>,
    active:BTreeMap<String,Run>,
    history:BTreeMap<String,Vec<Run>>,
}

#[derive(Clone,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    owner:String, army:String, old:MilitaryCell, enemy:String, target:MilitaryCell,
    station:String, day:i64, wage:i64, signer:Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    center:Option<String>,
}

// The original receipt is the exact Debug text of the nine fields.
// Direct station markets retain that wire representation and payee.
impl std::fmt::Debug for Request {
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result {
        let mut row=f.debug_struct("Request");
        row.field("owner",&self.owner).field("army",&self.army).field("old",&self.old)
            .field("enemy",&self.enemy).field("target",&self.target).field("station",&self.station)
            .field("day",&self.day).field("wage",&self.wage).field("signer",&self.signer);
        if let Some(c)=&self.center {row.field("center",c);}
        row.finish()
    }
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    order:Request, first:[f64;2], chase:Option<[f64;2]>, due:i64,
    withdrawn:bool, delivered:bool,
}

fn minutes(from:[f64;2],to:[f64;2])->i64 {
    (ground_distance_metres(from,to)*60./8000.).ceil().max(1.) as i64
}

impl Request {
    fn key(&self)->String {format!("motor:dispatch:{self:?}")}
    fn receipt(&self)->String {format!("army-runner:{}:{}",self.day,self.owner)}
    fn center(&self)->String {self.center.clone().unwrap_or_else(||format!("market:center:{}",self.station))}
    fn start(&self)->i64 {self.day*MINUTES_PER_DAY}
    fn reference(&self)->String {self.key()}
}
impl Orders {
    pub(super) fn empty(&self)->bool {
        self.origins.is_empty() && self.permits.is_empty() && self.active.is_empty() && self.history.is_empty() && self.radio.empty()
    }
    pub(super) fn receipts(&self)->impl Iterator<Item=String>+'_ {
        self.history.values().flatten().chain(self.active.values()).map(|r|r.order.receipt())
            .chain(self.radio.receipts())
    }
}
impl InitialWorld {
    pub(in crate::formal_bootstrap::army) fn govt_march(&mut self,id:&str) {
        let a=&self.armies.units[id];
        if let Some(goal)=a.destination {
            self.armies.motors.orders.origins.insert(id.into(),(a.government.clone(),goal));
        }
    }

    pub(in crate::formal_bootstrap::army) fn supersede_dispatch(&mut self,id:&str) {
        let b=&mut self.armies.motors.orders;
        b.origins.remove(id);
        b.permits.retain(|_,q|q.army!=id);
        b.radio.recall(id);
        for r in b.active.values_mut().filter(|r|r.order.army==id) {r.withdrawn=true;}
    }

    fn runner_threat(&self,owner:&str,id:&str)->Option<MilitaryCell>{
        let enemy=self.armies.units.get(id)?;
        if enemy.strength==0 || !self.at_war(owner,&enemy.government)
            || self.declared_opponent(&enemy.government).is_none()
            || !self.military_counter_public(enemy) || self.army_unavailable_for_land(id)
            || !self.home_commands_army(enemy) || self.army_relief_authority(self.deployed_district(enemy)?)!=Some(owner)
        {return None;}
        Some(enemy.cell)
    }

    fn runner_supplied(&self,a:&StrategicArmy,day:i64)->bool {
        a.supply==ArmySupply::Connected && self.army_supplied_by_home(a)
            && a.ordnance.last_day==Some(day) && a.ordnance.ammunition_bp>0
            && a.ordnance.rations.as_ref().is_some_and(|r|r.shortfall_milli()==0)
    }

    // Idle troops and units already covering a public incursion retain priority.
    fn runner_needed(&self,owner:&str,target:MilitaryCell,day:i64)->bool {
        !self.armies.units.iter().any(|(id,a)|{
            if a.government!=owner || a.strength==0 || self.army_unavailable_for_land(id)
                || !self.home_commands_army(a) {return false;}
            if same_space(a.cell,target) && self.armies.engaged(id) {return true;}
            if !self.runner_supplied(a,day) {return false;}
            match a.destination {
                Some(goal)=>same_space(goal,target) && self.validate_army_march(owner,id,goal).is_ok(),
                None=>same_space(a.cell,target) || !self.armies.pending.contains(id)
                    && self.validate_army_march(owner,id,target).is_ok(),
            }
        })
    }

    fn dispatch_permitted(&self,q:&Request,day:i64)->bool {
        let id=&q.army;
        let owner=q.owner.as_str();
        let Some(a)=self.armies.units.get(id) else{return false};
        let authority=match &q.signer {
            Some(p)=>p==&self.player && self.player_commands_government(owner) && self.player_commands_army(id),
            None=>!self.player_directs(owner) && !self.player_commands_army(id)
                && !self.government_cabinet(owner).is_some_and(|g|g.leader.as_ref()==Some(&self.player))
                && !self.armies.directives.contains_key(id)
                && self.armies.motors.orders.origins.get(id).is_some_and(|(gov,goal)|gov==owner && *goal==q.old),
        };
        authority && a.government==owner && a.recruiting_place==q.station
            && a.destination==Some(q.old) && !same_space(q.old,q.target) && !same_space(a.cell,q.target)
            && !self.armies.pending.contains(id) && self.home_commands_army(a)
            && self.runner_supplied(a,day) && !self.military_refuses_orders(id)
            && self.runner_threat(owner,&q.enemy)==Some(q.target)
            && !self.armies.units.iter().any(|(k,b)|b.strength>0 && same_space(q.old,b.cell)
                && self.military_counter_public(b) && self.at_war(owner,&b.government) && !self.army_unavailable_for_land(k))
            && self.public_works_authorized(owner,q.signer.as_deref())
            && self.runner_needed(owner,q.target,day) && self.validate_army_march(owner,id,q.old).is_ok()
            && self.validate_army_march(owner,id,q.target).is_ok()
    }

    fn runner_site(&self,q:&Request)->Option<(AdminId,[f64;2])>{
        let d=self.administrative_opening.station_district(self.transport.network(),&q.station)?;
        let p=self.place_coordinates(&q.station)?;
        let owner=q.owner.as_str();
        (self.armies.units.get(&q.army)?.district==d && q.center.as_ref().is_none_or(|c|
            self.market_unit_at(&q.station).is_some_and(|unit|self.stock_center(unit,&q.station)==*c))
            && self.supply_controller(d)==Some(owner) && self.fiscal_district_owner(d)==Some(owner)
            && !self.administration().get(d)?.contested && self.validate_concession_entry(owner,p).is_ok())
            .then_some((d,p))
    }

    fn runner_options(&self,owner:&str,day:i64,manual:bool,signal:bool)->Vec<Request> {
        let mut out=Vec::new();
        if !signal && self.armies.motors.orders.radio.transmitting(owner){return Vec::new();}
        if self.player_directs(owner)!=manual || self.declared_opponent(owner).is_none() {return Vec::new();}
        for (enemy,b) in &self.armies.units {
            let Some(target)=self.runner_threat(owner,enemy) else{continue};
            for (id,a) in &self.armies.units {
                if a.government!=owner {continue;}
                let Some(old)=a.destination else{continue};
                let direct=format!("market:center:{}",a.recruiting_place);
                let center=if self.macro_economy.local.contains_key(&direct){direct.clone()} else {
                    let Some(unit)=self.market_unit_at(&a.recruiting_place) else{continue};
                    self.stock_center(unit,&a.recruiting_place)
                };
                let Some(node)=self.macro_economy.local.get(&center) else{continue};
                let Some(wage)=node.paid_sector_work(day*MINUTES_PER_DAY)[1].0
                    .and_then(|n|n.checked_mul(8)).filter(|n|(1..=MAX_AMOUNT).contains(n)) else{continue};
                let q=Request{owner:owner.into(),army:id.clone(),old,enemy:enemy.clone(),target,
                    station:a.recruiting_place.clone(),center:(center!=direct).then_some(center),
                    day,wage,signer:manual.then(||self.player.clone())};
                let Some((_,start))=self.runner_site(&q) else{continue};
                if !self.dispatch_permitted(&q,day-1) || !signal && (minutes(start,a.point)>240
                    || self.tow_path(owner,start,a.point).is_none() || self.tow_path(owner,a.point,start).is_none()){continue;}
                out.push((ground_distance_metres(a.point,b.point) as u64,q));
            }
        }
        out.sort_by_key(|x|x.0);
        out.into_iter().map(|(_,q)|q).collect()
    }

    pub(in crate::formal_bootstrap) fn dispatch_field_orders(&mut self,day:i64,minute:i64,
        local:&mut BTreeMap<String,LocalInputs>)->io::Result<()> {
        let b=&self.armies.motors.orders;
        let mut owners=b.origins.iter().filter_map(|(id,(owner,goal))|
            self.armies.units.get(id).filter(|a|a.destination==Some(*goal)).map(|_|owner.clone()))
            .collect::<BTreeSet<_>>();
        let mut signed=std::mem::take(&mut self.armies.motors.orders.permits);
        owners.extend(signed.keys().cloned());
        for owner in owners {
            let permit=signed.remove(&owner);
            if self.armies.motors.orders.active.contains_key(&owner) || self.player_directs(&owner)!=permit.is_some()
                || self.military_pay_overdue(&owner) || permit.is_none() && self.fiscal_standing(&owner).is_some_and(|s|s.under_pressure)
            {continue;}
            let Some(q)=self.runner_options(&owner,day,permit.is_some(),false).into_iter()
                .find(|q|permit.as_ref().is_none_or(|p|q==p)) else{continue};
            let Some((district,_))=self.runner_site(&q) else{continue};
            let center=q.center();
            let id=q.receipt();
            let Some(a)=self.ledger.default_account(&owner) else{continue};
            let free=i128::from(self.discretionary_cash(&owner))-i128::from(self.wages.unpaid_for(a.account_id));
            let Ok(worker)=self.ledger.opening_class_account(&center,0) else{continue};
            let Some(input)=local.get_mut(&center) else{continue};
            if q.wage>a.available || i128::from(q.wage)>free/if permit.is_some(){1}else{10}
                || self.ledger.has_payment_batch(&id) || self.ledger.retired_order(&id) || self.ledger.payment(&id).is_some()
                || self.ledger.room_for_receipt(&worker).unwrap_or(0)<q.wage
                || input.people*input.classes[0]<1. || self.macro_economy.spare_hours(&center,input.hours)<8.
                || !self.macro_economy.reserve_motor_hours(&center,day,input,district,8){continue;}
            if let Err(e)=self.review_budget_bill(&owner,Bill::Army(1)){
                input.hours+=8.;
                *input.resources.district_budget(district).unwrap()+=8.;
                if is_veto(&e){continue;}
                return Err(e);
            }
            let payer=self.ledger.treasury_account(&owner)?;
            self.ledger.transfer(&id,&payer,&worker,q.wage,minute,"wage",&q.reference())?;
            let first=self.armies.units[&q.army].point;
            let due=minute+minutes(self.place_coordinates(&q.station).unwrap(),first);
            self.armies.motors.orders.active.insert(owner,Run{order:q,first,chase:None,due,withdrawn:false,delivered:false});
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn next_runner_minute(&self)->Option<i64>{
        self.armies.motors.orders.active.values().map(|r|r.due).min()
    }

    pub(in crate::formal_bootstrap) fn deliver_field_orders(&mut self,minute:i64) {
        let b=&self.armies.motors.orders;
        if b.active.is_empty(){return;}
        let due=b.active.iter().filter(|(_,r)|r.due<=minute).map(|(o,_)|o.clone()).collect::<Vec<_>>();
        for owner in due {
            let mut r=self.armies.motors.orders.active.remove(&owner).unwrap();
            let q=&r.order;
            if let Some((_,start))=self.runner_site(q).filter(|_|!r.withdrawn && r.due==minute
                && !self.ledger.disputed(&q.receipt()) && self.dispatch_permitted(q,q.day)) {
                let point=self.armies.units[&q.army].point;
                let reached=r.chase.unwrap_or(r.first);
                let onward=if reached==point {0}else{minutes(reached,point)};
                if (reached==point || r.chase.is_none())
                    && minute+onward+minutes(point,start)<=q.start()+480
                    && self.tow_path(&owner,start,r.first).is_some()
                    && (r.chase.is_none() || self.tow_path(&owner,r.first,reached).is_some())
                    && (onward==0 || self.tow_path(&owner,reached,point).is_some())
                    && self.tow_path(&owner,point,start).is_some() {
                    if onward!=0 {
                        r.chase=Some(point);
                        r.due+=onward;
                        self.armies.motors.orders.active.insert(owner,r);
                        continue;
                    }
                    if self.order_army_march(&owner,&q.army,q.target).is_ok() {
                        r.delivered=true;
                        if q.signer.is_none(){self.govt_march(&q.army);}
                    }
                }
            }
            // An autonomous order authorizes only one attempt. A failed
            // runner cannot keep drawing wages against yesterday's march.
            if !r.delivered && !r.withdrawn && q.signer.is_none(){self.armies.motors.orders.origins.remove(&q.army);}
            self.armies.motors.orders.history.entry(owner).or_default().push(r);
        }
    }

    pub(super) fn dispatch_choices(&self,owner:&str)->Vec<(String,String)>{
        let b=&self.armies.motors.orders;
        let mut rows=Vec::new();
        if let Some(r)=b.history.get(owner).and_then(|v|v.last()){
            rows.push((String::new(),format!("信使 · {} · 第{}日第{}分 · {} · 已付{}",
                r.order.army,r.order.day,r.due-r.order.start(),if r.delivered{"已改派"}else{"未改派，原令不变"},
                self.organization_currency(owner).amount(r.order.wage))));
        }
        if let Some(r)=b.active.get(owner){
            rows.push((if r.withdrawn {String::new()}else{format!("motor:dispatch:withdraw:{}",r.order.receipt())},
                format!("{} · {} · 第{}分到达 · 已派照付",if r.withdrawn{"改令已撤"}else{"撤回改令"},r.order.army,r.due-r.order.start())));
        }else if let Some(q)=b.permits.get(owner){
            rows.push((format!("motor:dispatch:cancel:{}",q.receipt()),format!("取消次日信使 · {} · 尚未付款",q.army)));
        }else{
            for q in self.runner_options(owner,self.clock.current_day()+1,true,false){
                rows.push((q.key(),format!("次晨派信使 · {} 追送 {} 改赴 {} 所在防区 {:?} · 快步8公里/时，往返限8小时 · 失联照付{}",
                    q.station,q.army,q.enemy,q.target,self.organization_currency(owner).amount(q.wage))));
            }
        }
        rows
    }

    pub(super) fn sign_dispatch(&mut self,owner:&str,key:&str)->io::Result<()>{
        if key.starts_with("motor:dispatch:cancel:") {self.armies.motors.orders.permits.remove(owner);}
        else if key.starts_with("motor:dispatch:withdraw:") {self.armies.motors.orders.active.get_mut(owner).unwrap().withdrawn=true;}
        else {
            let q=self.runner_options(owner,self.clock.current_day()+1,true,false).into_iter()
                .find(|q|q.key()==key).ok_or_else(||invalid("改令授权已变更"))?;
            self.armies.motors.orders.origins.remove(&q.army);
            self.armies.motors.orders.permits.insert(owner.into(),q);
        }
        Ok(())
    }

    pub(super) fn validate_army_field_orders(&self)->io::Result<()>{
        self.validate_radios()?;
        let b=&self.armies.motors.orders;
        let now=self.clock.snapshot().total_minutes;
        let day=self.clock.current_day();
        let bad=||invalid("invalid field dispatch");
        let cell=|x:MilitaryCell|strategic(x) && x.topology()==self.military_grid_topology();
        let valid=|owner:&str,q:&Request|q.owner==owner && !owner.is_empty() && q.army!=q.enemy
            && self.armies.units.contains_key(&q.army) && self.armies.units.contains_key(&q.enemy)
            && cell(q.old) && cell(q.target) && !same_space(q.old,q.target)
            && q.signer.as_ref().is_none_or(|s|!s.is_empty()) && (1..=MAX_AMOUNT).contains(&q.wage)
            && q.wage%8==0 && self.place_coordinates(&q.station).is_some();
        if b.origins.iter().any(|(id,(o,x))|o.is_empty() || !cell(*x) || !self.armies.units.contains_key(id))
            || b.permits.iter().any(|(o,q)|!valid(o,q) || q.day!=day+1 || q.signer.is_none() || b.active.contains_key(o))
        {return Err(bad());}
        let mut seen=BTreeSet::new();
        for (o,r,active) in b.active.iter().map(|(o,r)|(o,r,true)).chain(
            b.history.iter().flat_map(|(o,v)|v.iter().map(move |r|(o,r,false)))){
            let q=&r.order;
            let coords=|p:[f64;2]|(-180.0..=180.0).contains(&p[0]) && (-90.0..=90.0).contains(&p[1]);
            if !valid(o,q) || !(1..=day).contains(&q.day) || !seen.insert(q.receipt())
                || !coords(r.first) || r.chase.is_some_and(|p|!coords(p) || p==r.first)
                || active!=(r.due>now) || r.delivered && (active || r.withdrawn) {return Err(bad());}
            let start=self.place_coordinates(&q.station).ok_or_else(bad)?;
            let out=minutes(start,r.first);
            let pursuit=r.chase.map_or(0,|p|minutes(r.first,p));
            let worker=self.ledger.opening_class_account(&q.center(),0)?;
            if out>240 || out+pursuit+minutes(r.chase.unwrap_or(r.first),start)>480
                || r.due!=q.start()+out+pursuit || self.ledger.payment_minute(&q.receipt())!=Some(q.start())
                || !self.ledger.has_payment(&q.receipt(),&format!("account:treasury:{o}"),&worker,q.wage,"wage",&q.reference())
            {return Err(bad());}
        }
        Ok(())
    }
}
