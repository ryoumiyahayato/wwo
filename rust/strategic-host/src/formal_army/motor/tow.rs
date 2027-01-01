// A single depot truck supports a march or a forward deployment.
// Both quotes include the approach and empty return.
use super::*;
#[path="guns.rs"]
mod guns;
#[path="rockets.rs"]
mod rockets;
#[path="fuel.rs"]
mod fuel;
use fuel::MOBILE;
use rockets::ROCKETS;
use guns::GUNS;
const TOW:&str="motorized_artillery";
const RIDE:&str="motorized_infantry";

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Towing {
    closed:BTreeMap<String,u32>,
    signed:BTreeMap<String,Ticket>,
    trips:BTreeMap<String,Ticket>,
    #[serde(skip)]
    drivers:BTreeMap<String,Ticket>,
}

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Ticket {
    manual:bool,
    day:i64,slot:String,id:String,goal:MilitaryCell,from:[f64;2],to:[f64;2],
    sets:u64,approach:i64,distance:i64,gain:u64,rate:i64,oil:i64,
    #[serde(default)]
    riders:u64,
    #[serde(default)]
    defense:bool,
    #[serde(default,skip_serializing_if="Option::is_none")]
    rockets:Option<rockets::Issue>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    relay:Option<fuel::Relay>,
}

impl Towing {
    pub(super) fn empty(&self)->bool {self.signed.is_empty() && self.trips.is_empty() && self.closed.is_empty()}
    pub(super) fn ordered(&self,slot:&str)->bool {self.signed.contains_key(slot) || self.signed.values().any(|t|t.relief(slot))}
    pub(super) fn busy(&self,slot:&str)->bool {self.drivers.contains_key(slot) || self.drivers.values().any(|t|t.relief(slot))}
    pub(super) fn ran(&self,slot:&str,day:i64)->bool {self.trips.contains_key(&format!("tow:{slot}:{day}"))
        || self.trips.values().any(|t|t.day==day && t.relief(slot))}
    pub(super) fn clear(&mut self) {self.drivers.clear();}
    pub(super) fn receipts(&self)->impl Iterator<Item=String>+'_ {self.trips.keys().cloned()}
}

impl Ticket {
    fn batch(&self)->String {format!("tow:{}:{}",self.slot,self.day)}
    fn subject(&self)->&'static str {if self.rockets.is_some() {ROCKETS} else if self.defense {GUNS} else if self.riders>0 {RIDE} else {TOW}}
    // 16 places at 120 kg including kit leave room for all return fuel.
    // All but the last batch require the truck to return empty to pickup.
    fn batches(&self)->i64 {self.riders.div_ceil(16) as i64}
    fn metres(&self)->i64 {
        2*(self.approach+self.distance+(self.batches()-1).max(0)*self.gain as i64)
    }
    fn relief(&self,slot:&str)->bool {self.relay.as_ref().is_some_and(|r|r.slot==slot)}
    fn hours(&self)->i64 {self.relay.as_ref().map_or_else(||(self.metres()+7500+1250*self.batches()+14999)/15000,|r|r.driver(self))}
    fn fuel(&self)->i64 {(3*self.metres()+9999)/10000}
    fn total(&self)->Option<i64> {
        if !(0..=56_250).contains(&self.approach) || !(1..=56_250-self.approach).contains(&self.distance)
            || self.rate<=0 || self.oil<=0 || self.gain>MARCH_LEG_METRES || self.defense!=(self.gain==0)
            || self.defense && (!(1..=2).contains(&self.sets) || !(29..=251).contains(&self.distance))
            || self.gain>self.distance as u64 || (self.sets==0)==(self.riders==0)
            || self.riders>1440 || self.hours()>8 {return None;}
        let extra=if let Some(r)=&self.relay {r.extra(self)?}else if let Some(r)=&self.rockets {r.extra(self)?}else{0};
        self.rate.checked_mul(self.hours())?.checked_add(self.oil)?.checked_add(extra).filter(|n|*n<=MAX_AMOUNT)
    }
    fn key(&self)->String {
        let mut key=format!("motor:{}:{}:{}:{:?}:{:?}:{:?}:{}:{}:{}:{}:{}:{}",self.batch(),self.manual,self.id,self.goal,self.from,
            self.to,self.sets,self.approach,self.distance,self.gain,self.rate,self.oil);
        if self.riders>0 {key.push_str(&format!(":riders:{}",self.riders));}
        if let Some(r)=&self.rockets {key.push_str(&r.key());}
        else if self.defense {key.push_str(":anti-tank");}
        if let Some(r)=&self.relay {key.push_str(&r.key());}
        key
    }
}

impl InitialWorld {
    fn towing_site(&self,t:&Ticket)->Option<&Load> {
        Some(&self.armies.motors.fleet.get(&t.slot)?.purchase.load)
    }

    pub(super) fn tow_path(&self,owner:&str,mut from:[f64;2],to:[f64;2])->Option<i64> {
        let distance=ground_distance_metres(from,to).ceil() as i64;
        if distance>56_250 {return None;}
        for _ in 0..12 {
            let (next,arrived)=march_leg(from,to,MARCH_LEG_METRES as f64);
            let district=self.administrative_opening.district_at(next)?;
            let cell=self.world_military_cell_at(next,5)?;
            if self.supply_controller(district)!=Some(owner)
                || self.administration().get(district)?.occupation!=crate::administrative::Occupation::Unoccupied
                || !self.administrative_opening.land_segment(from,next).ok()?
                || self.armies.units.values().any(|a|a.strength>0 && same_space(cell,a.cell)
                    && self.at_war(owner,&a.government)) {return None;}
            self.validate_concession_entry(owner,next).ok()?;
            if arrived {return Some(distance);}
            from=next;
        }
        None
    }

    fn tow_limit(&self,fuel:i64)->Option<u64> {
        // The same physical field sets are counted by equipped_personnel.
        // Two milli of machinery plus thirty milli of steel per artillery post.
        let economy=&self.macro_economy;
        let grams=economy.truck_payload_grams("machinery",2)?+economy.truck_payload_grams("steel",30)?;
        u64::try_from((2_000_000-fuel*1000)/grams).ok()
    }

    fn tow_sets(&self,a:&StrategicArmy,fuel:i64)->Option<u64> {
        let sets=a.equipped_personnel().1.min(self.tow_limit(fuel)?);
        (sets>0).then_some(sets)
    }

    pub(in crate::formal_bootstrap) fn tow_study_site(&self,owner:&str)->bool {
        self.armies.motors.fleet.values().any(|v|{
            let l=&v.purchase.load;
            l.owner==owner && self.supply_controller(l.site)==Some(owner)
                && self.armies.units.iter().any(|(id,a)|a.government==owner && a.equipped_personnel().1>0
                    && self.home_commands_army(a) && !self.army_unavailable_for_land(id)
                    && self.place_coordinates(&l.station).is_some_and(|p|self.tow_path(owner,p,a.point).is_some()))
        })
    }

    fn riders(a:&StrategicArmy)->Option<u64> {
        let c=a.effective_composition();
        (c.infantry>0 && c.infantry<=1440 && c.artillery==0 && c.armor==0
            && a.equipment_coverage()==10_000 && a.condition.organization_bp>=7500).then_some(c.infantry)
    }

    pub(in crate::formal_bootstrap) fn ride_study_site(&self,owner:&str)->bool {
        self.armies.motors.fleet.values().any(|v|{
            let l=&v.purchase.load;
            l.owner==owner && self.supply_controller(l.site)==Some(owner)
                && self.armies.units.iter().any(|(id,a)|a.government==owner && Self::riders(a).is_some()
                    && self.home_commands_army(a) && !self.army_unavailable_for_land(id)
                    && self.place_coordinates(&l.station).is_some_and(|p|self.tow_path(owner,p,a.point).is_some()))
        })
    }

    pub(super) fn tow_assigned_today(&self,id:&str,day:i64)->bool {
        let b=&self.armies.motors.towing;
        b.signed.values().chain(b.drivers.values()).chain(b.trips.values()).any(|t|t.id==id && t.day==day)
    }
    fn tow_eligible(&self,l:&Load,id:&str,day:i64)->bool {
        if self.medium_assigned_today(id,day){return false;}
        let owner=&l.owner;
        let Some(a)=self.armies.units.get(id) else {return false};
        a.government==*owner && a.destination.is_some() && self.can_order_army_march(owner,id)
            && (if Self::riders(a).is_some() {
                self.technology_known_by(owner,RIDE,day-1)
            } else {
                self.technology_known_by(owner,TOW,day-1)
                    && self.technology_known_by(owner,"quick_firing_field_guns",day-1)
            })
            && self.army_supplied_by_home(a) && self.military_counter_public(a)
            && !self.armies.pending.contains(&id.to_owned())
            && !self.org_registry.allocation.stopped(owner,"consumables")
            && !self.org_registry.allocation.stopped(id,"machinery")
            && !self.military_pay_overdue(owner) && self.supply_controller(l.site)==Some(owner)
            && self.public_works_authorized(owner,self.player_directs(owner).then_some(self.player.as_str()))
            && !a.ordnance.rail_supported && a.condition.organization_bp>=7500 && a.ordnance.maintenance_bp>0
    }

    fn tow_cost(&self,t:&mut Ticket)->Option<()> {
        self.cost_for_shift(t,false)
    }

    fn cost_for_shift(&self,t:&mut Ticket,study:bool)->Option<()> {
        let l=self.towing_site(t)?;
        let node=self.macro_economy.local.get(&l.center)?;
        if let Ok(price)=self.macro_economy.construction_input_quote(&node.unit,&l.center,"kerosene",t.fuel()) {
            if t.relay.is_some(){return None;}
            t.oil=price;
        }else{
            self.relay_quote(t,study)?;
        }
        let cash=self.ledger.default_account(&l.owner)?;
        let total=t.total()?;
        let auto=!self.player_directs(&l.owner);
        let free=i128::from(self.discretionary_cash(&l.owner))-i128::from(self.wages.unpaid_for(cash.account_id));
        if total>cash.available || i128::from(total)>free/if auto {10} else {1}
            || auto && self.fiscal_standing(&l.owner).is_some_and(|s|s.under_pressure)
            || self.ledger.has_payment_batch(&t.batch()) || self.ledger.retired_order(&t.batch()) {return None;}
        Some(())
    }

    fn tow_gain(a:&StrategicArmy,base:u64,sets:u64)->u64 {
        let formation=a.formation_modifiers();
        if formation.rail || a.strength==0 {return 0;}
        // Keep fractions through the 30% artillery drag and readiness
        // calculation. Only the final metre count is rounded down.
        let gain=u128::from(base)*3*u128::from(sets)*u128::from(formation.mobility_readiness)
            /(10*10_000*u128::from(a.strength));
        let drag=base*(formation.artillery*3/10)/10_000;
        (gain as u64).min(drag).min(MARCH_LEG_METRES)
    }

    fn tow_quote(&self,slot:&str,id:&str,day:i64)->Option<Ticket> {
        self.tow_forecast(slot,id,day,false)
    }
    fn tow_forecast(&self,slot:&str,id:&str,day:i64,study:bool)->Option<Ticket> {
        let book=&self.armies.motors;
        let v=book.fleet.get(slot)?;
        let l=&v.purchase.load;
        if book.held.contains_key(slot) || book.duty.contains_key(slot) || book.engineers.busy(slot,day)
            || book.engineers.ordered(slot) || book.rescue.occupied(slot,day)
            || v.latest.as_ref().unwrap_or(&v.purchase).day>=u32::try_from(day).ok()?
            || book.towing.ran(slot,day) || book.towing.signed.values().any(|s|s.relief(slot)) {return None;}
        let a=&self.armies.units[id];
        if a.destination.is_none() {return self.gun_quote(slot,l,id,day);}
        if !self.tow_eligible(l,id,day) {return None;}
        let approach=self.tow_path(&l.owner,self.place_coordinates(&l.station)?,a.point)?;
        let goal=a.destination?;
        let end=self.land_march_point(goal).ok()??;
        let communications=self.technology_modifier_basis_points(&l.owner,Modifier::MilitaryCommunications).unwrap_or(0);
        let base=a.condition.clone().march_metres(DAILY_MARCH_METRES,communications);
        let ordinary=a.ordnance.clone().march_metres(base,a.formation_modifiers()
            .mobility_bp(crate::land_battle::FormationTerrain::Open));
        let riders=Self::riders(a).unwrap_or(0);
        let (sets,gain)=if riders>0 {
            let batches=riders.div_ceil(16) as i64;
            // 15 km/h, eight driver hours, half an hour of preparation and
            // five minutes per loading. Meet at the end of the foot march.
            let spare=112_500-2*(approach+ordinary as i64+1)-1250*batches;
            let mut gain=(spare.max(0)/(2*batches)) as u64;
            if a.effective_composition().cavalry>0 {
                gain=gain.min((base*3/2).saturating_sub(ordinary));
            }
            (0,gain.min(MARCH_LEG_METRES))
        } else {
            let sets=self.tow_sets(a,34)?;
            (sets,Self::tow_gain(a,base,sets))
        };
        if gain==0 {return None;}
        let (to,_)=march_leg(a.point,end,(ordinary+gain) as f64);
        let distance=self.tow_path(&l.owner,a.point,to)?;
        if distance<=ordinary as i64 || distance+approach>56_250 {return None;}
        let rate=self.macro_economy.local.get(&l.center)?.paid_sector_work(day*MINUTES_PER_DAY)[1].0?;
        let mut t=Ticket{manual:self.player_directs(&l.owner),slot:slot.into(),id:id.into(),day,goal,from:a.point,to,sets,approach,
            distance,gain:gain.min(distance as u64-ordinary),rate,oil:0,riders,defense:false,rockets:None,relay:None};
        self.cost_for_shift(&mut t,study)?;
        Some(t)
    }
}

impl InitialWorld {
    pub(super) fn reserve_tow_drivers(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>) {
        let b=&mut self.armies.motors;
        let mut latest=BTreeMap::new();
        for t in b.towing.trips.values() {
            let last=latest.entry((t.slot.clone(),t.subject())).or_insert(0);
            *last=(*last).max(t.day);
            if t.relay.is_some(){
                let last=latest.entry((t.slot.clone(),MOBILE)).or_insert(0);
                *last=(*last).max(t.day);
            }
        }
        b.towing.trips.retain(|key,t|{
            if t.manual || t.rockets.is_some() || t.day==latest[&(t.slot.clone(),t.subject())] || !self.ledger.before_window((t.day+1)*MINUTES_PER_DAY-1)
                || t.relay.is_some() && (t.day==latest[&(t.slot.clone(),MOBILE)]
                    || ["relief","tanker"].iter().any(|part|self.ledger.disputed(&format!("{key}:{part}"))))
                || ["driver","oil"].iter().any(|part|self.ledger.disputed(&format!("{key}:{part}"))) {return true;}
            *b.towing.closed.entry(t.slot.clone()).or_default()+=1;
            false
        });
        b.towing.signed.retain(|_,t|t.day>=day);
        b.towing.drivers.clear();
        if b.fleet.is_empty() {return;}
        let mut units=self.armies.units.iter().filter(|(_,a)|a.complete_sets()>0
            || a.destination.is_some() && Self::riders(a).is_some())
            .map(|(id,_)|(std::cmp::Reverse(self.army_directive(id).priority),id.clone())).collect::<Vec<_>>();
        units.sort();
        for (_,id) in units {
            if self.medium_assigned_today(&id,day){continue;}
            let b=&self.armies.motors;
            let best=b.fleet.iter().filter_map(|(slot,v)|{
                let l=&v.purchase.load;
                if l.owner!=self.armies.units[&id].government || b.towing.busy(slot) {return None;}
                let t=self.tow_quote(slot,&id,day)?;
                if self.player_directs(&l.owner) && b.towing.signed.get(slot).is_none_or(|s|s.key()!=t.key()) {return None;}
                Some(t)
            }).min_by_key(|t|t.total().unwrap());
            let Some(t)=best else {continue};
            if t.relay.is_some(){
                if self.reserve_relay(&t,local){self.armies.motors.towing.drivers.insert(t.slot.clone(),t);}
                continue;
            }
            let l=self.towing_site(&t).unwrap();
            let work=t.hours()+t.rockets.as_ref().map_or(0,|r|r.assembly());
            if local.get_mut(&l.center).is_some_and(|input|
                (t.rockets.is_none() || input.people*input.classes[0]>=1.+(work-t.hours()) as f64/8.)
                && self.macro_economy.reserve_motor_hours(&l.center,day,input,l.site,work)) {
                self.armies.motors.towing.drivers.insert(t.slot.clone(),t);
            }
        }
        self.armies.motors.towing.signed.retain(|_,t|t.day>day);
    }

    pub(in crate::formal_bootstrap::army) fn finish_tow_day(&mut self) {
        self.armies.motors.towing.clear();
    }

    // Called only when ordinary movement is exhausted. If the unchanged
    // command can cover an additional clear leg, tow those same field sets
    // for the measured day's march, then reverse that route to the depot.
    pub(in crate::formal_bootstrap::army) fn finish_tow(&mut self,id:&str,end:[f64;2],base:u64,
        sites:&board::Sites)->io::Result<()> {
        let Some(mut t)=self.armies.motors.towing.drivers.values().find(|t|!t.defense && t.id==id).cloned()
            else {return Ok(())};
        let Some(l)=self.towing_site(&t) else {return Ok(())};
        let owner=l.owner.clone();
        let a=&self.armies.units[id];
        if t.day!=self.clock.current_day() || a.destination!=Some(t.goal) || !self.tow_eligible(l,id,t.day)
            || self.army_enemy(id).is_some() || self.enemy_objective(sites,a,a.cell,None).is_some()
            || self.place_coordinates(&l.station).and_then(|p|self.tow_path(&owner,p,t.from))!=Some(t.approach)
            || t.riders>0 && Self::riders(a)!=Some(t.riders)
            || t.sets>0 && self.tow_sets(a,34).is_none_or(|n|n<t.sets) {return Ok(());}
        let allowed=if t.riders>0 {t.gain} else {Self::tow_gain(a,base,t.sets).min(t.gain)};
        if allowed==0 {return Ok(());}
        let (next,arrived)=march_leg(a.point,end,allowed as f64);
        let Some(cell)=self.world_military_cell_at(next,t.goal.size_km) else {return Ok(())};
        let Some(distance)=self.tow_path(&owner,t.from,next) else {return Ok(())};
        let Some(gain)=self.tow_path(&owner,a.point,next) else {return Ok(())};
        if distance>t.distance || gain<=0 || self.enemy_objective(sites,a,cell,None).is_some() {return Ok(());}
        let limit=t.total().unwrap();
        let hours=t.hours();
        let tanker=t.relay.as_ref().map(|r|r.hours(&t));
        t.gain=allowed.min(gain as u64);
        t.distance=distance;
        t.to=next;
        if self.tow_cost(&mut t).is_none() || t.total().unwrap()>limit || t.hours()>hours
            || t.relay.as_ref().map(|r|r.hours(&t))>tanker {return Ok(());}
        if !self.pay_tow(&t)? {return Ok(());}
        let a=self.armies.units.get_mut(id).unwrap();
        a.leave_post();
        a.point=next;
        a.cell=cell;
        if arrived {a.destination=None;}
        self.armies.motors.towing.drivers.remove(&t.slot);
        self.armies.motors.towing.trips.insert(t.batch(),t);
        Ok(())
    }

    fn pay_tow(&mut self,t:&Ticket)->io::Result<bool> {
        if t.relay.is_some(){return self.pay_relay(t);}
        if t.rockets.is_some(){return self.pay_rocket(t);}
        let Some(l)=self.towing_site(t) else {return Ok(false)};
        let owner=l.owner.clone();
        let center=l.center.clone();
        let node=&self.macro_economy.local[&center];
        let unit=node.unit.clone();
        let market=self.macro_economy.markets()[&unit].id.clone();
        let market_id=Ledger::market_account_id(&market);
        let Ok(worker)=self.ledger.opening_class_account(&center,0) else {return Ok(false)};
        let batch=t.batch();
        let wage=t.rate*t.hours();
        let oil=format!("{batch}:oil");
        let driver=format!("{batch}:driver");
        if self.ledger.payment(&oil).is_some() || self.ledger.payment(&driver).is_some()
            || node.receipts_due>MAX_AMOUNT-t.oil || self.ledger.room_for_receipt(&market_id).unwrap_or(MAX_AMOUNT)<t.oil
            || self.ledger.room_for_receipt(&worker).unwrap_or(0)<wage {return Ok(false);}
        if let Err(e)=self.review_budget_bill(&owner,Bill::Army(if t.defense {7*t.sets} else {1})) {
            if is_veto(&e) {return Ok(false);}
            return Err(e);
        }
        let payer=self.ledger.treasury_account(&owner)?;
        let minute=self.clock.snapshot().total_minutes;
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&unit,&center,&[("kerosene",t.fuel())],|prices|{
            if prices!=[t.oil] {return Err(invalid("牵引往返煤油报价已变"));}
            ledger.with_market_seller(&market,|book|book.batch_payment(&batch,&[
                PaymentLeg{id:&oil,from:&payer,to:&market_id,amount:t.oil,kind:"goods",reference:"kerosene"},
                PaymentLeg{id:&driver,from:&payer,to:&worker,amount:wage,kind:"wage",reference:&t.key()},
            ],minute,&BTreeMap::new()))
        })?;
        Ok(true)
    }

    pub(super) fn validate_tows(&self)->io::Result<()> {
        let b=&self.armies.motors;
        if !self.valid_gun_posts() {return Err(invalid("反坦克炮部署与当日派车记录不符"));}
        if b.towing.closed.iter().any(|(slot,&n)|!b.fleet.contains_key(slot) || i64::from(n)>self.clock.current_day()) {
            return Err(invalid("已结清牵引趟数无效"));
        }
        for (paid,orders) in [(false,&b.towing.signed),(true,&b.towing.trips)] {
            for (key,t) in orders {
                let Some(l)=self.towing_site(t) else {return Err(invalid("牵引车不存在"))};
                let v=&b.fleet[&t.slot];
                if t.total().is_none() || t.id.is_empty() || !strategic(t.goal)
                    || !t.from.iter().chain(&t.to).all(|x|x.is_finite())
                    || t.day<=i64::from(v.purchase.day) || t.day>self.clock.current_day()+1
                    || v.trips().any(|r|i64::from(r.day)==t.day)
                    || !self.technology_known_by(&l.owner,t.subject(),t.day-1)
                    || self.ledger.has_payment_batch(&t.batch())!=paid
                    || (ground_distance_metres(t.from,t.to)-t.distance as f64).abs()>1.01
                    || self.place_coordinates(&l.station).is_none_or(|p|ground_distance_metres(p,t.from).ceil() as i64!=t.approach)
                    || t.sets>self.tow_limit(t.fuel()).unwrap_or(0)
                    || !paid && (!t.manual || key!=&t.slot || t.day!=self.clock.current_day()+1 || b.held.contains_key(key))
                    || paid && (*key!=t.batch() || t.day>self.clock.current_day() || !self.tow_paid(t,l))
                {return Err(invalid("牵引任务与车辆、行程或付款不符"));}
            }
        }
        if !self.valid_launchers(){return Err(invalid("火箭炮发射架、弹批或配送记录不符"));}
        if !self.valid_fuel_relays(){return Err(invalid("返程油站与出车凭证不符"));}
        Ok(())
    }

    fn tow_paid(&self,t:&Ticket,l:&Load)->bool {
        if t.relay.is_some(){return self.relay_paid(t,l);}
        if t.rockets.is_some(){return self.rocket_paid(t,l);}
        let Some(node)=self.macro_economy.local.get(&l.center) else {return false};
        let Ok(worker)=self.ledger.opening_class_account(&l.center,0) else {return false};
        let seller=Ledger::market_account_id(&self.macro_economy.markets()[&node.unit].id);
        let payer=format!("account:treasury:{}",l.owner);
        let oil=format!("{}:oil",t.batch());
        let driver=format!("{}:driver",t.batch());
        self.ledger.has_payment(&oil,&payer,&seller,t.oil,"goods","kerosene")
            && self.ledger.has_payment(&driver,&payer,&worker,t.hours()*t.rate,"wage",&t.key())
            && [&oil,&driver].into_iter().all(|k|self.ledger.payment_minute(k).is_some_and(|m|m/MINUTES_PER_DAY==t.day))
    }

    pub(super) fn tow_choices(&self,owner:&str)->Vec<(String,String)> {
        let mut out=Vec::new();
        let book=&self.armies.motors;
        let day=self.clock.current_day()+1;
        let detail=|t:&Ticket|{
            let load=if let Some(r)=&t.rockets {
                let frame=if r.frame.is_some() {"原架补弹，钢50千克"}else{"新架，钢350千克，机械0.02组"};
                let state=if r.spent.is_some() {"已齐射"}else{"供一次齐射，使用后间隔一整日再补"};
                format!("火箭炮7人 · {frame} · 弹药折算440千克 · 装配{}工时 · {state}",r.assembly())
            } else if t.defense {format!("反坦克炮{}组 · {}人 · 前出{}米",t.sets,7*t.sets,t.distance)}
                else if t.riders>0 {format!("步兵{}人分{}批接力{}米",t.riders,t.batches(),t.gain)}
                else {format!("{}炮位牵引{}米",t.sets,t.distance)};
            let relay=t.relay.as_ref().map_or_else(String::new,|r|format!(" · {}",r.label(t)));
            format!("{} · {} · 含接车及空返共{}米 · 本站煤油{}千克 · 司机{}小时{relay} · 合计{}",
                t.id,load,t.metres(),t.fuel()-t.relay.as_ref().map_or(0,|r|r.delivered),t.hours(),self.organization_currency(owner).amount(t.total().unwrap()))
        };
        for (slot,v) in &book.fleet {
            let l=&v.purchase.load;
            if l.owner!=owner {continue;}
            if let Some(n)=book.towing.closed.get(slot) {
                out.push((String::new(),format!("{} · 已结清军团派车{}趟",l.station,n)));
            }
            for t in book.towing.trips.values().filter(|t|t.slot==*slot) {
                let extra=if t.defense {String::new()} else {format!(" · 增行{}米",t.gain)};
                out.push((String::new(),format!("第{}日 · {} · {}{extra}",t.day,l.station,detail(t))));
            }
            if let Some(t)=book.towing.signed.get(slot) {
                out.push((format!("motor:tow-cancel:{}",t.key()),format!("撤回{}派车单 · {}",l.station,detail(t))));
                continue;
            }
            if book.permit(owner,&l.station).is_some() {continue;}
            for (id,a) in &self.armies.units {
                if a.government!=owner || book.towing.signed.values().any(|t|t.id==*id) {continue;}
                if let Some(t)=self.tow_quote(slot,id,day) {
                    out.push((t.key(),format!("{} 次日派车一次 · {} · 按实程结算，报价封顶",l.station,detail(&t))));
                }
            }
        }
        out
    }

    pub(super) fn sign_tow(&mut self,owner:&str,key:&str)->io::Result<()> {
        if key.starts_with("motor:tow-cancel:") {
            self.armies.motors.towing.signed.retain(|_,t|format!("motor:tow-cancel:{}",t.key())!=key);
            return Ok(());
        }
        for (slot,v) in &self.armies.motors.fleet {
            if v.purchase.load.owner!=owner {continue;}
            for id in self.armies.units.keys() {
                let Some(t)=self.tow_quote(slot,id,self.clock.current_day()+1) else {continue};
                if t.key()==key {
                    self.armies.motors.towing.signed.insert(slot.clone(),t);
                    return Ok(());
                }
            }
        }
        Err(invalid("牵引命令已失效"))
    }

    pub(super) fn tow_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        if !out.has(TOW) && !out.has(RIDE) && !out.has(GUNS) && !out.has(ROCKETS) && !out.has(MOBILE) {return;}
        let b=&self.armies.motors.towing;
        for t in b.signed.values() {
            if let Some(l)=self.towing_site(t).filter(|l|l.owner==owner) {
                if out.has(t.subject()) {out.signed(t.subject(),t.day-1,&l.station,"次日军团派车单");}
                if out.has(MOBILE) && t.relay.is_some(){out.signed(MOBILE,t.day-1,&l.station,"双站返程送油单");}
            }
        }
        for t in b.trips.values() {
            if let Some(l)=self.towing_site(t).filter(|l|l.owner==owner) {
                if (out.has(t.subject()) || t.relay.is_some() && out.has(MOBILE)) && self.tow_paid(t,l)
                    && ["driver","oil"].iter().all(|part|!self.ledger.disputed(&format!("{}:{part}",t.batch()))) {
                    if let Some(r)=&t.relay {
                        if r.disputed(self,t) {continue;}
                        if out.has(MOBILE){out.used(MOBILE,t.day,&r.slot,r.delivered,"千克返程煤油");}
                        if !out.has(t.subject()){continue;}
                    }
                    if let Some(r)=&t.rockets {
                        if r.disputed(self,t) {continue;}
                        out.installed(ROCKETS,t.day,&t.id,"实到一批专用弹药");
                        if let Some(d)=r.spent {out.used(ROCKETS,d,&t.id,1,"次齐射");}
                    }else if t.defense {out.installed(GUNS,t.day,&t.id,format!("牵引部署{}个炮组 · {}人",t.sets,t.sets*7));}
                    else if t.riders>0 {out.used(RIDE,t.day,&l.station,t.gain as i64*t.riders as i64,"人米接力");}
                    else {out.used(TOW,t.day,&l.station,t.distance,"米牵引");}
                }
            }
        }
    }
}
