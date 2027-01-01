//! A light bridge belongs to one direct reinforcement party. It provides no
//! civil capacity and does not change the permanent repair queue.
use super::*;
use crate::{formal_clock::MINUTES_PER_DAY, formal_ledger::{Ledger,PaymentLeg,MAX_AMOUNT,TRANSPORT_ACCOUNT},
    formal_population::CohortId, transport::TransportMode};

// Six paid garrison infantry, two full drill shifts and one shift surveying
// and preparing approaches (8 hours each). The newly enlisted only ride.
const CREW:u32=6;
const MAX_PARTY:u32=12;
const SHIFTS:i64=3;
const KIT:[&str;3]=["steel","lumber","machinery"];

pub(super) enum Pass {
    Quoted(i64,i64,String),
    Booked(u64,Crossing),
}

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap::army) struct Detail {
    owner:String,
    point:[f64;2],
    pub(in crate::formal_bootstrap::army) infantry:u64,
    from:String,
    segment:String,
    started:i64,
    close:i64,
}

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Crossing {
    #[serde(default,skip_serializing_if="Option::is_none")]
    damage:Option<i64>,
    segment:String,
    market:String,
    prices:[i64;3],
    engineer:String,
    work:Detail,
}

impl InitialWorld {
    // A paid crossing may be surveyed only for a real gap in service.
    // Do not re-evaluate this live condition against tickets already issued.
    fn field_gap(&self,edge:&str,from:&str,to:&str,owner:&str,target:&str)->bool {
        !edge.starts_with("paid-road:") || self.bridge_survey_target(edge,owner,from).is_some()
            && self.paid_replacement_need(target).is_some_and(|n|n>=u64::from(CREW))
            && !self.transport.network().passenger_link(from,to,CREW)
    }
    pub(in crate::formal_bootstrap::army) fn trained_bridge_crew(&self,id:&str,day:i64)->Option<(&str,i64)> {
        let a=self.armies.units.get(id)?;
        let e=a.condition.engineers.as_ref()?;
        if e.close!=day-1 || e.close-e.started<2 || e.point!=a.point || e.owner!=a.government {return None;}
        let leg=self.transport.network().segment(&e.segment)?;
        let to=if leg.from==e.from {&leg.to} else {&leg.from};
        (self.transport.military_bridge(&e.from,to,CREW)==Some(e.segment.as_str()))
            .then_some((&e.segment,e.close-e.started))
    }

    fn prepared_bridge(&self,id:&str,e:&Detail)->bool {
        let shifts=e.close.saturating_sub(e.started);
        shifts>=SHIFTS || shifts==SHIFTS-1 &&
            self.survey_completed(&e.owner,&e.from,id,&e.segment,e.close)
    }

    pub(in crate::formal_bootstrap::army) fn live_motor_survey(&self,id:&str,edge:&str,day:i64)->bool {
        self.armies.troop_transits.values().any(|t|t.bridge.as_ref()
            .is_some_and(|c|c.engineer==id && c.segment==edge && c.work.close==day))
    }

    pub(in crate::formal_bootstrap::army) fn engineer_shift(&self,id:&str,day:i64)->Option<(&str,bool)> {
        let a=self.armies.units.get(id)?;
        let e=a.condition.engineers.as_ref()?;
        if e.close!=day-1 || self.engineer_site(id,a)?!=e.from {return None;}
        if e.close-e.started>=2 {return Some((&e.segment,false));}
        if e.close-e.started!=1 {return None;}
        self.armies.units.iter().any(|(target,b)|{
            if id==target || b.government!=e.owner || b.destination.is_some() ||
                self.transport.network().routing_node(&b.recruiting_place)!=Some(e.from.as_str())
                || self.paid_replacement_need(target).is_none_or(|n|n<u64::from(CREW))
                || self.armies.troop_transits.values().any(|t|t.army==*target) {return false;}
            let Some(d)=self.deployed_district(b) else {return false};
            let Some(to)=self.reinforcement_station(&e.owner,d,b.point) else {return false};
            self.reinforcement_authorized(&e.owner,b,d)
                && self.transport.military_bridge(&e.from,to,CREW)==Some(e.segment.as_str())
                && self.field_gap(&e.segment,&e.from,to,&e.owner,target)
                && (!e.segment.starts_with("paid-road:") || self.bridge_damage_day(&e.segment).is_some_and(|d|e.started>=d)
                    && self.army_volunteers(&e.owner,b.district,&b.pool,u64::from(CREW)).is_ok_and(|(n,_)|n==u64::from(CREW))
                    && self.reinforce_issue(target,d,u64::from(CREW)).is_ok())
        }).then_some((&e.segment,true))
    }

    pub(in crate::formal_bootstrap) fn bridge_receipts(&self)->impl Iterator<Item=String>+'_ {
        self.armies.troop_transits.iter().filter(|(_,t)|t.bridge.is_some()).flat_map(|(&id,_)|
            KIT.map(|g|format!("bridge-party:{id}:{g}")))
    }

    pub(in crate::formal_bootstrap::army) fn engineer_site(&self,id:&str,a:&StrategicArmy)->Option<&str> {
        let day=self.clock.current_day();
        if a.condition.arrears_centimes!=0 || !a.condition.payroll_posting_day().is_some_and(|d|(day-1..=day).contains(&d))
            || a.condition.organization_bp<7500 || !self.field_trial_site(id,a).0
            || a.issued_personnel().0.saturating_sub(a.effective_composition().cavalry)
                .saturating_sub(6*a.deployed_guns())<u64::from(CREW)
            || self.armies.troop_transits.values().any(|t|t.bridge.as_ref().is_some_and(|c|c.engineer==id))
        {return None;}
        let station=self.reinforcement_station(&a.government,self.deployed_district(a)?,a.point)?;
        (self.place_coordinates(station)==Some(a.point)).then_some(station)
    }

    pub(in crate::formal_bootstrap::army) fn close_engineer_detail(&mut self,id:&str) {
        let a=&self.armies.units[id];
        let owner=a.government.as_str();
        let day=self.clock.current_day();
        let next=(||{
            if !self.technology_known_by(owner,"bridging_engineers",day) || a.ordnance.last_day!=Some(day)
                || self.military_pay_overdue(owner) || self.license_research_stopped(owner)
                || !self.public_works_authorized(owner,self.player_directs(owner).then_some(self.player.as_str()))
            {return None;}
            let from=self.engineer_site(id,a)?;
            let segment=self.armies.units.iter().find_map(|(target,b)|{
                if target==id || b.government!=owner || b.destination.is_some()
                    || self.transport.network().routing_node(&b.recruiting_place)!=Some(from)
                    || !self.can_order_army_march(owner,target)
                    || self.armies.troop_transits.values().any(|t|t.army==*target)
                {return None;}
                let d=self.deployed_district(b)?;
                if !self.reinforcement_authorized(owner,b,d){return None;}
                let to=self.reinforcement_station(owner,d,b.point)?;
                self.transport.military_bridge(from,to,CREW).filter(|edge|self.field_gap(edge,from,to,owner,target))
            }).or_else(||self.motor_road_site(owner,from))?;
            if self.armies.units.iter().any(|(other,b)|other!=id && b.condition.engineers.as_ref()
                .is_some_and(|e|e.owner==owner && e.segment==segment && e.close>=day-1)) {return None;}
            let started=a.condition.engineers.as_ref().filter(|e|e.owner==owner && e.point==a.point
                && e.segment==segment && e.from==from && (day-1..=day).contains(&e.close)
                && self.bridge_damage_day(segment).is_none_or(|hit|e.started>=hit)).map_or(day,|e|e.started);
            Some(Detail{owner:owner.into(),point:a.point,infantry:a.effective_composition().infantry,
                from:from.into(),segment:segment.into(),started,close:day})
        })();
        self.armies.units.get_mut(id).unwrap().condition.engineers=next;
    }

    pub(in crate::formal_bootstrap::army) fn valid_engineer_detail(&self,a:&StrategicArmy)->bool {
        a.condition.engineers.as_ref().is_none_or(|e|e.owner==a.government && e.point==a.point
            && a.destination.is_none() && self.place_coordinates(&e.from)==Some(e.point)
            && e.close==self.clock.current_day() && e.started>=0 && e.started<=e.close
            && e.infantry>=u64::from(CREW) && a.effective_composition().infantry>=e.infantry
            && self.transport.network().segment(&e.segment).is_some_and(|leg|leg.from==e.from || leg.to==e.from)
            && self.technology_known_by(&e.owner,"bridging_engineers",e.started))
    }

    pub(in crate::formal_bootstrap::army) fn bridge_muster_site(&self,owner:&str)->bool {
        if self.technology_known_by(owner,"bridging_engineers",self.clock.current_day()) {return false;}
        let network=self.transport.network();
        // A staffed depot can price the same kit used by the smallest party
        // without creating a casualty, damaged span or replacement order.
        if self.armies.units.iter().any(|(id,a)|{
            if a.government!=owner || !self.can_order_army_march(owner,id){return false;}
            let Some(from)=self.engineer_site(id,a) else{return false;};
            let Some((center,_))=self.administrative_market_book().and_then(|b|b.districts.get(&a.district)) else{return false;};
            let n=i64::from(CREW);
            network.segments().any(|e|!e.prototype_only && matches!(e.mode,TransportMode::Road|TransportMode::Rail)
                && (e.from==from || e.to==from))
                && self.drill_budget(owner,center,&[("steel",500*n),("lumber",650*n),("machinery",1000)],0)
        }) {return true;}
        self.armies.units.iter().any(|(id,a)|{
            if a.government!=owner || a.destination.is_some() || !self.can_order_army_march(owner,id)
                || self.armies.troop_transits.values().any(|t|t.army==*id) {return false;}
            let Some(d)=self.deployed_district(a) else {return false};
            let Some(from)=network.routing_node(&a.recruiting_place) else {return false};
            let Some(to)=self.reinforcement_station(owner,d,a.point) else {return false};
            self.transport.military_bridge(from,to,CREW).is_some_and(|edge|self.field_gap(edge,from,to,owner,id))
                && self.armies.units.iter().any(|(other,b)|other!=id && b.government==owner && self.engineer_site(other,b)==Some(from))
                && self.administrative_opening.station_district(network,from)==Some(a.district)
                && self.reinforcement_authorized(owner,a,d)
                && self.army_volunteers(owner,a.district,&a.pool,u64::from(CREW)).is_ok_and(|(n,_)|n==u64::from(CREW))
                && self.reinforce_issue(id,d,u64::from(CREW)).is_ok()
        })
    }

    pub(super) fn book_bridge_batch(&mut self,owner:&str,id:&str,from:&str,to:&str,seats:u32,
        budget:i64,pool:&str,assignments:&[(CohortId,u64,u64)],preview:bool)->io::Result<Option<Pass>> {
        let player=self.player_directs(owner);
        if !(CREW..=MAX_PARTY).contains(&seats)
            || !self.technology_known_by(owner,"bridging_engineers",self.clock.current_day())
            || !self.public_works_authorized(owner,player.then_some(self.player.as_str()))
            || !player && (self.license_research_stopped(owner) || self.fiscal_standing(owner).is_some_and(|s|s.under_pressure))
            || self.military_pay_overdue(owner) {return Ok(None);}
        let district=self.armies.units[id].district;
        let Some(edge)=self.transport.military_bridge(from,to,seats) else {return Ok(None)};
        let damage=self.bridge_damage_day(edge);
        if edge.starts_with("paid-road:") && (self.bridge_survey_target(edge,owner,from).is_none()
            || self.paid_replacement_need(id).is_none_or(|n|n<u64::from(seats))
            || KIT.iter().any(|g|self.org_registry.allocation.stopped(owner,g) || self.org_registry.allocation.stopped(edge,g)))
        {return Ok(None);}
        let day=self.clock.current_day();
        let Some((engineer,work))=self.armies.units.iter().find_map(|(other,a)|{
            let e=a.condition.engineers.as_ref()?;
            (other!=id && a.government==owner && e.owner==owner && e.segment==edge && e.from==from
                && (!edge.starts_with("paid-road:") || self.bridge_damage_day(edge).is_some_and(|d|e.started>=d))
                && e.point==a.point && self.prepared_bridge(other,e) && (day-1..=day).contains(&e.close)
                && self.engineer_site(other,a)==Some(from)).then(||(other.clone(),e.clone()))
        }) else {return Ok(None)};
        let Some((center,_))=self.administrative_market_book().and_then(|b|b.districts.get(&district)) else {return Ok(None)};
        let center=center.clone();
        let Some(local)=self.macro_economy.local.get(&center) else {return Ok(None)};
        let unit=local.unit.clone();
        let Some(market)=self.macro_economy.markets().get(&unit).map(|m|m.id.clone()) else {return Ok(None)};
        let seller=Ledger::market_account_id(&market);
        let Some(cash)=self.ledger.default_account(owner) else {return Ok(None)};
        let payer=cash.account_id.to_owned();
        let room=(i128::from(self.discretionary_cash(owner).min(cash.available))-i128::from(self.wages.unpaid_for(&payer)))
            .min(i128::from(budget));
        let minute=self.clock.snapshot().total_minutes;
        let pending=match self.transport.prepare_military_bridge(from,to,seats,minute) {
            Ok(p)=>p,
            Err(e) if e.kind()==io::ErrorKind::InvalidInput=>return Ok(None),
            Err(e)=>return Err(e),
        };
        let fare=pending.plan().fare_centimes();
        let segment=pending.plan().route().legs[0].segment_id.clone();
        let booking=pending.id();
        let n=i64::from(seats);
        let lots=[("steel",500*n),("lumber",650*n),("machinery",1000)];
        let mut prices=[0;3];
        for (i,(g,qty)) in lots.into_iter().enumerate() {
            let Ok(price)=self.macro_economy.construction_input_quote(&unit,&center,g,qty) else {return Ok(None)};
            if price<=0 {return Ok(None);}
            prices[i]=price;
        }
        let Some(materials)=prices.into_iter().try_fold(0i64,i64::checked_add).filter(|v|*v<=MAX_AMOUNT) else {return Ok(None)};
        if fare<=0 || i128::from(fare)+i128::from(materials)>room || local.receipts_due>MAX_AMOUNT-materials
            || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<materials
            || self.ledger.room_for_receipt(TRANSPORT_ACCOUNT).unwrap_or(0)<fare {return Ok(None);}
        if preview {return Ok(Some(Pass::Quoted(fare,materials,segment)));}
        let target=TroopTransit::target(booking);
        let mut enlisted=0;
        let result=(|| {
            for (cohort,take,reserved) in assignments {
                self.service.enlist_cohort(&self.population,pool,cohort,target.clone(),*take,*reserved,true)?;
                enlisted+=1;
            }
            let batch=format!("bridge-party:{booking}");
            let reference=format!("transport:{booking}");
            let ticket=format!("transport:fare:{booking}");
            let ids=lots.map(|(g,_)|format!("{batch}:{g}"));
            let ledger=&mut self.ledger;
            self.macro_economy.purchase_construction_inputs(&unit,&center,&lots,|costs|{
                if costs!=prices.as_slice() {return Err(invalid("bridge materials repriced"));}
                let mut legs:Vec<_>=lots.iter().enumerate().map(|(i,(g,_))|
                    PaymentLeg{id:&ids[i],from:&payer,to:&seller,amount:prices[i],kind:"goods",reference:g}).collect();
                legs.push(PaymentLeg{id:&ticket,from:&payer,to:TRANSPORT_ACCOUNT,amount:fare,kind:"transport_fare",reference:&reference});
                ledger.with_market_seller(&market,|l|l.batch_payment(&batch,&legs,minute,&BTreeMap::new()))
            })
        })();
        if let Err(e)=result {
            for (cohort,take,_) in &assignments[..enlisted] {
                self.service.release_cohort(pool,cohort,&target,*take)?;
            }
            return Err(e);
        }
        let booking=pending.commit();
        self.armies.units.get_mut(&engineer).unwrap().condition.engineers=None;
        Ok(Some(Pass::Booked(booking,Crossing{segment,market,prices,engineer,work,damage})))
    }

    pub(in crate::formal_bootstrap) fn validate_bridge_departures(&self)->io::Result<()> {
        for (&booking,t) in &self.armies.troop_transits {
            let Some(c)=&t.bridge else{continue};
            let Some(hit)=c.damage else{continue};
            let day=self.transport.plan(booking).ok_or_else(||invalid("临时步桥无票"))?.departure_minute()/MINUTES_PER_DAY;
            if c.work.started<hit || self.bridge_survey_record(&c.segment,&t.owner,&t.from,hit,day).is_none(){
                return Err(invalid("临时步桥与桥损记录不符"));
            }
        }
        Ok(())
    }

    pub(super) fn valid_bridge_batch(&self,booking:u64,row:&TroopTransit)->bool {
        let batch=format!("bridge-party:{booking}");
        let Some(c)=&row.bridge else {return !self.ledger.has_payment_batch(&batch)};
        let Some(plan)=self.transport.plan(booking) else {return false};
        let minute=plan.departure_minute();
        let Some(payer)=self.ledger.default_account(&row.owner) else {return false};
        let seller=Ledger::market_account_id(&c.market);
        self.ledger.has_payment_batch(&batch) && (CREW..=MAX_PARTY).contains(&row.members)
            && c.segment.starts_with("paid-road:")==plan.temporary_party()
            && plan.temporary_party()==c.damage.is_some()
            && c.engineer!=row.army && self.armies.units.contains_key(&c.engineer)
            && c.work.owner==row.owner && c.work.from==row.from && c.work.segment==c.segment
            && c.work.infantry>=u64::from(CREW)
            && self.place_coordinates(&row.from)==Some(c.work.point)
            && c.work.started>=0 && self.prepared_bridge(&c.engineer,&c.work)
            && (minute/MINUTES_PER_DAY-1..=minute/MINUTES_PER_DAY).contains(&c.work.close)
            && self.technology_known_by(&row.owner,"bridging_engineers",c.work.started)
            && !self.armies.troop_transits.iter().any(|(&k,t)|k!=booking && t.bridge.as_ref().is_some_and(|b|b.engineer==c.engineer))
            && self.technology_known_by(&row.owner,"bridging_engineers",minute/MINUTES_PER_DAY)
            && self.transport.moving(booking) && plan.first_departure_minute()==minute
            && matches!(plan.route().legs.as_slice(),[leg] if leg.segment_id==c.segment && !leg.prototype_only
                && matches!(leg.mode,TransportMode::Rail|TransportMode::Road))
            && self.ledger.payment_minute(&format!("transport:fare:{booking}"))==Some(minute)
            && KIT.into_iter().enumerate().all(|(i,g)|{
                let payment=format!("{batch}:{g}");
                c.prices[i]>0 && self.ledger.payment_minute(&payment)==Some(minute)
                    && self.ledger.has_payment(&payment,payer.account_id,&seller,c.prices[i],"goods",g)
            })
    }
}
