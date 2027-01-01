//! Competing uses of the uncommitted housing construction envelope.
//! A battle identifies an affected district. It does not damage nearby homes.
use super::*;
#[path="reconstruction/works.rs"]
mod works;
use crate::{formal_bootstrap::{ConstructionPhase,CityParcel},formal_clock::ClockSnapshot,
    formal_ledger::{Ledger,PaymentLeg,MAX_AMOUNT},formal_macro::housing::Houses};

const TECH:&str="postwar_reconstruction";
const PERIOD:i64=28;
const HOME:u8=1;
const RAIL:u8=2;
const WORKS:u8=3;
const NAMES:[&str;4]=["撤销","战区存量住宅待修","战损铁路","原财政代建厂房"];
#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Book{
    track:BTreeMap<String,Hit>,
    waiting:BTreeMap<String,Job>,
    bays:BTreeMap<String,Hit>,
    first:BTreeMap<String,Job>,
    last:BTreeMap<String,Job>,
    orders:BTreeMap<AdminId,Order>,
    permits:BTreeMap<String,Order>,
    #[serde(skip)] reopened:bool,
}
impl Book{
    pub(super) fn empty(&self)->bool{
        self.track.is_empty() && self.waiting.is_empty() && self.bays.is_empty() && self.first.is_empty()
            && self.last.is_empty() && self.orders.is_empty() && self.permits.is_empty()
    }
}

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Hit{
    d:AdminId,battle:u64,at:ClockSnapshot,asset:String,kind:u8,quantity:u32,protected:i64,
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Order{
    owner:String,signer:String,day:i64,limit:i64,kind:u8,battle:u64,asset:String,
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Job{
    owner:String,center:String,market:String,day:i64,hit:Hit,kind:u8,n:u32,rate:i64,
    candidates:u8,prioritized:bool,order:Option<Order>,
    assent:Option<Order>,
}
impl Job{
    pub(super) fn key(&self)->String{
        if self.kind==RAIL{return format!("rail-repair:{}:{}",self.day,self.hit.asset);}
        format!("rebuild:{}:{}:{}:{}",self.hit.battle,self.hit.d.index(),self.day,self.kind)
    }
    fn hours(&self)->i64{match self.kind{HOME=>i64::from(self.n),RAIL=>8*i64::from(self.n),_=>8}}
    fn materials(&self)->Vec<(&'static str,i64)>{
        let n=i64::from(self.n);
        match self.kind{
            HOME=>vec![("timber",8*n),("lumber",18*n),("cement",12*n),("glass",n),("steel",n)],
            RAIL=>vec![("steel",500*n),("lumber",650*n)],
            _=>vec![("cement",4*n),("steel",n),("lumber",n)],
        }
    }
}

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn rebuilding_receipts(&self)->impl Iterator<Item=String>+'_{
        let b=&self.technology_v2.rebuilding;
        b.first.values().chain(b.last.values()).chain(b.waiting.values()).map(Job::key)
    }
    pub(in crate::formal_bootstrap) fn rebuilding_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(TECH){return;}
        let b=&self.technology_v2.rebuilding;
        for (d,o) in &b.orders{
            if o.owner==owner && self.clock.current_day()-o.day<=PERIOD && self.rebuilding_authority(*d,owner){
                out.signed(TECH,o.day,format!("区{}",d.index()),NAMES[o.kind as usize]);
            }
        }
        if let Some(j)=b.last.get(owner).filter(|j|j.prioritized){
            let key=j.key();
            if self.ledger.disputed(&format!("{key}:wage")) || j.materials().iter().any(|(g,_)|self.ledger.disputed(&format!("{key}:{g}"))){return;}
            let title=format!("{} 区{} · {}",j.center,j.hit.d.index(),NAMES[j.kind as usize]);
            out.installed(TECH,j.day,title.clone(),format!("原投资额度内先修 · {}工时",j.hours()));
            out.used(TECH,j.day,title,i64::from(j.n),if j.kind==RAIL{"槽恢复"}else{"平方米复用"});
        }
    }

    fn credible_hit(&self,h:&Hit)->bool{
        if h.battle==0 || h.protected<0 || !self.historic_battle_id(h.battle) && self.land_battle_record().is_none_or(|b|b.id!=h.battle)
            || h.quantity==0 || GameClock::restore(h.at).is_err() || h.at.total_minutes>self.clock.snapshot().total_minutes{return false;}
        if let Some(b)=self.land_battle_record().into_iter().chain(self.land_battle_history()).find(|b|b.id==h.battle){
            if b.started_minute.is_some_and(|m|m>h.at.total_minutes) || b.ended_minute.is_some_and(|m|m<h.at.total_minutes){return false;}
        }
        match h.kind{
            WORKS=>self.construction_records().any(|r|r.economy.as_ref().is_some_and(|e|
                e.plant.firm()==h.asset && e.plant.district_id==h.d && h.quantity==r.project.footprint_m2.min(36))
                && r.transitions.iter().any(|t|t.phase==ConstructionPhase::Completed && t.minute<=h.at.total_minutes)
                && self.city_parcel_battle_event(&r.project.parcel).is_some_and(|ev|ev.at.total_minutes>=h.at.total_minutes)),
            RAIL=>self.transport.network().segment(&h.asset).is_some_and(|e|!e.prototype_only && e.mode==TransportMode::Rail
                && h.quantity<=e.profile.capacity_units && [&e.from,&e.to].iter().any(|n|
                    self.administrative_opening.station_district(self.transport.network(),n)==Some(h.d))),
            _=>false,
        }
    }
    fn valid_rebuilding_order(&self,o:&Order,permit:bool)->bool{
        (0..=self.clock.current_day()).contains(&o.day) && self.person_profile(&o.signer).is_ok()
            && o.battle>0 && !o.asset.is_empty() && if permit{o.kind==WORKS && o.limit==0}
            else{self.political_organization(&o.owner).is_some() && (1..=MAX_AMOUNT).contains(&o.limit)
                && (HOME..=WORKS).contains(&o.kind) && (o.kind==WORKS || self.technology_known_by(&o.owner,TECH,o.day))}
    }
    pub(super) fn valid_rebuilding_bill(&self,j:&Job)->Option<()>{
        if !(1..=self.clock.current_day()).contains(&j.day) || j.hit.at.total_minutes>j.day*MINUTES_PER_DAY
            || !self.credible_hit(&j.hit) || self.political_organization(&j.owner).is_none()
            || j.rate<=0 || j.n==0 || !(HOME..=WORKS).contains(&j.kind)
            || j.kind!=HOME && j.hit.kind!=j.kind || j.candidates & !14!=0 || j.candidates & (1<<j.kind)==0
            || j.kind==WORKS && j.n!=j.hit.quantity || j.kind!=WORKS && j.n>8 || j.kind==RAIL && j.n>j.hit.quantity
            || j.prioritized && (j.candidates.count_ones()<2 || !self.technology_known_by(&j.owner,TECH,j.day-1))
            || j.kind==HOME && !j.prioritized {return None;}
        let key=j.key();
        let l=&self.ledger;
        let worker=l.opening_class_account(&j.center,0).ok()?;
        let payer=format!("account:treasury:{}",j.owner);
        let seller=Ledger::market_account_id(&j.market);
        let wage=j.hours().checked_mul(j.rate)?;
        let id=format!("{key}:wage");
        let minute=j.day*MINUTES_PER_DAY;
        if !l.has_payment_batch(&key) || l.payment_minute(&id)!=Some(minute)
            || !l.has_payment(&id,&payer,&worker,wage,"wage",&j.hit.asset){return None;}
        let mut total=wage;
        for (g,_) in j.materials(){
            let id=format!("{key}:{g}");
            let m=l.payment(&id)?;
            if m.amount<=0 || m.minute!=minute || !l.has_payment(&id,&payer,&seller,m.amount,"goods",g){return None;}
            total=total.checked_add(m.amount)?;
        }
        if let Some(a)=&j.assent{
            if !self.valid_rebuilding_order(a,true) || j.kind!=WORKS || a.battle!=j.hit.battle || a.asset!=j.hit.asset
                || !(1..=PERIOD).contains(&(j.day-a.day)) || self.bay_sponsor(&j.hit)!=Some(a.owner.as_str()){return None;}
        }
        if let Some(o)=&j.order{
            if !self.valid_rebuilding_order(o,false) || o.limit<total || o.owner!=j.owner || o.kind!=j.kind
                || o.battle!=j.hit.battle || o.asset!=j.hit.asset || !(1..=PERIOD).contains(&(j.day-o.day)){return None;}
        }
        Some(())
    }
    pub(in crate::formal_bootstrap) fn validate_rebuilding(&self)->io::Result<()>{
        let b=&self.technology_v2.rebuilding;
        if b.bays.iter().any(|(k,h)|h.kind!=WORKS || k!=&h.asset || !self.credible_hit(h))
            || b.track.iter().any(|(k,h)|h.kind!=RAIL || k!=&h.asset || !self.credible_hit(h))
            || b.waiting.iter().any(|(edge,j)|edge!=j.section() || !j.restored_slot() || self.valid_rebuilding_bill(j).is_none()
                || self.clock.current_day()-j.day>PERIOD || !self.service_observation_allowed(&j.owner,"steam_railway",j.day))
            || b.first.iter().any(|(gov,j)|gov!=&j.owner || j.candidates.count_ones()<2 || self.valid_rebuilding_bill(j).is_none())
            || b.last.iter().any(|(gov,j)|gov!=&j.owner || self.valid_rebuilding_bill(j).is_none())
            || b.orders.values().any(|o|!self.valid_rebuilding_order(o,false))
            || b.permits.iter().any(|(k,o)|k!=&o.asset || !self.valid_rebuilding_order(o,true)){
            return Err(invalid("战区建设权属、受损资产或修复原账不符"));
        }
        Ok(())
    }
    fn bay_sponsor(&self,hit:&Hit)->Option<&str>{
        let plant=self.enterprises.construction.plant(&hit.asset)?;
        self.enterprises.construction.sponsor(&plant.organization())
    }
    fn bay_assent(&self,h:&Hit,day:i64)->bool{
        let Some(sponsor)=self.bay_sponsor(h) else{return false};
        let Some(p)=self.enterprises.construction.plant(&h.asset) else{return false};
        if !self.organization_operating(sponsor) || self.enterprises.stopped.contains(&h.asset)
            || [sponsor,&p.organization()].iter().any(|o|self.org_registry.allocation.stopped(o,"production")){
            return false;
        }
        match self.technology_v2.rebuilding.permits.get(&h.asset){
            Some(o)=>o.signer==self.player && o.battle==h.battle && o.owner==sponsor
                && self.player_directs(sponsor) && (1..=PERIOD).contains(&(day-o.day)),
            None=>!self.player_directs(sponsor),
        }
    }
    fn rebuilding_actions(&self,owner:&str)->Vec<(String,String,AdminId,Order,bool)>{
        let b=&self.technology_v2.rebuilding;
        let mut rows=Vec::new();
        if b.empty() || !self.player_directs(owner){return rows;}
        let day=self.clock.current_day();
        let mut push=|d:AdminId,o:Order,permit:bool,title:String|{
            let key=format!("{}:{}:{}:{}:{}:{}",d.index(),o.battle,o.kind,o.limit,permit,o.asset);
            rows.push((key,title,d,o,permit));
        };
        for (&d,o) in b.orders.iter().filter(|(_,o)|o.owner==owner){
            let mut cancel=o.clone();cancel.kind=0;
            push(d,cancel,false,format!("撤销区{}{}工令 · 第{}日到期",d.index(),NAMES[o.kind as usize],o.day+PERIOD));
        }
        let make=|h:&Hit,kind,limit|Order{owner:owner.into(),signer:self.player.clone(),day,limit,kind,battle:h.battle,asset:h.asset.clone()};
        for h in b.bays.values().filter(|h|self.bay_sponsor(h)==Some(owner) && self.closed_battle(h)){
            let open=b.permits.get(&h.asset).is_none_or(|o|o.owner!=owner);
            push(h.d,make(h,if open{WORKS}else{0},0),true,
                format!("{} · {}原建厂房复工，28日内有效，工程款由原财政付款方另审",h.asset,if open{"同意"}else{"撤回"}));
        }
        if !self.player_commands_government(owner){return rows;}
        let cap=self.discretionary_cash(owner).min(MAX_AMOUNT);
        if cap<=0{return rows;}
        let skilled=self.technology_known_by(owner,TECH,day);
        let districts=b.track.values().chain(b.bays.values()).map(|h|h.d).collect::<BTreeSet<_>>();
        for d in districts{
            let [rail,bay]=self.available_repairs(d,owner);
            let Some(hit)=rail.as_ref().or(bay.as_ref()) else{continue};
            let pending=self.administrative_market_book().and_then(|m|m.districts.get(&d))
                .and_then(|(c,_)|self.macro_economy.local.get(c)).and_then(|n|n.housing.as_ref())
                .and_then(|v|v.districts.get(&d)).map_or(0,|h|h.repair_needed());
            let choice=skilled && (pending>0) as u8+rail.is_some() as u8+bay.is_some() as u8>=2;
            for (kind,trigger) in [(HOME,(pending>0 && choice).then_some(hit)),(RAIL,rail.as_ref().filter(|_|choice)),(WORKS,bay.as_ref())]{
                let Some(h)=trigger else{continue};
                let scope=match kind{
                    RAIL=>format!("缺{}槽",self.transport.rail_repair_queue()[&h.asset]),
                    HOME=>format!("待修{pending}平方米，非炮损认定"),
                    _=>format!("原址{}平方米，须原委托方同意",h.quantity),
                };
                push(d,make(h,kind,cap),false,format!("区{} {} · {} · {scope} · 28日一次，先留原维修及验线款，挤占新建住房余额，上限{cap}",
                    d.index(),NAMES[kind as usize],h.asset));
            }
        }
        rows
    }
    pub(in crate::formal_bootstrap) fn rebuilding_choices(&self,owner:&str)->Vec<(String,String)>{
        self.rebuilding_actions(owner).into_iter().map(|(key,label,..)|(key,label)).collect()
    }
    pub(in crate::formal_bootstrap) fn sign_rebuilding(&mut self,owner:&str,key:&str)->io::Result<()>{
        let (_,_,d,o,permit)=self.rebuilding_actions(owner).into_iter().find(|(k,..)|k==key)
            .ok_or_else(||invalid("战区施工权限、工地或预算已变"))?;
        let b=&mut self.technology_v2.rebuilding;
        if permit{
            if o.kind==0{b.permits.remove(&o.asset);}else{b.permits.insert(o.asset.clone(),o);}
        }else if o.kind==0{b.orders.remove(&d);}else{b.orders.insert(d,o);}
        Ok(())
    }
    // A single paid shift per district review, after legacy housing repairs
    // and meter commitments, before new dwellings. Use the same workers,
    // escrow-free treasury ceiling and the same contemporaneous market.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::formal_bootstrap) fn rebuild_before_expansion(&mut self,owner:&str,d:AdminId,center:&str,day:i64,
        minute:i64,rate:i64,room:i64,h:&mut Houses,hours:f64)->io::Result<(i64,i64)>{
        let b=&self.technology_v2.rebuilding;
        if b.track.is_empty() && b.bays.is_empty() || rate<=0 || room<=0 || hours<1. || !hours.is_finite()
            || self.org_registry.allocation.stopped(owner,"housing"){return Ok((0,0));}
        let [rail,bay]=self.available_repairs(d,owner);
        let bay=bay.filter(|h|self.bay_assent(h,day));
        let Some(hit)=rail.as_ref().or(bay.as_ref()) else{return Ok((0,0))};
        let order=b.orders.get(&d).filter(|o|o.owner==owner).cloned();
        let direct=self.player_directs(owner);
        if direct!=order.is_some() || order.as_ref().is_some_and(|o|
            o.signer!=self.player || !(1..=PERIOD).contains(&(day-o.day)) || !self.player_commands_government(owner)){
            return Ok((0,0));
        }
        let cap=room.min(self.discretionary_cash(owner)).min(order.as_ref().map_or(room,|p|p.limit));
        let skilled=self.technology_known_by(owner,TECH,day-1);
        let units=h.repair_needed().min(8) as u32;
        let slots=rail.as_ref().map_or(0,|r|self.transport.rail_repair_queue()[&r.asset].min(8));
        let candidates:u8=(if units>0{1<<HOME}else{0})|(if slots>0{1<<RAIL}else{0})|(if bay.is_some(){1<<WORKS}else{0});
        let ranked=skilled && candidates.count_ones()>=2;
        let mut kinds=vec![WORKS];
        if ranked{
            kinds=vec![RAIL,WORKS,HOME];
            kinds.sort_by_key(|&k|std::cmp::Reverse(match k{
                HOME=>h.crowded_residents().min(64),RAIL=>8*u64::from(slots),_=>if bay.is_some(){36}else{0},
            }));
        }
        if let Some(o)=&order{kinds.retain(|k|*k==o.kind);}
        let node=&self.macro_economy.local[center];
        let unit=node.unit.clone();
        let market=self.macro_economy.markets()[&unit].id.clone();
        let seller=Ledger::market_account_id(&market);
        let payer=self.ledger.treasury_account(owner)?;
        let worker=self.ledger.opening_class_account(center,0)?;
        let seller_room=self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT).min(MAX_AMOUNT-node.receipts_due);
        let worker_room=self.ledger.room_for_receipt(&worker).unwrap_or(0);
        for kind in kinds{
            let (trigger,n)=match kind{
                RAIL if slots>0=>(rail.as_ref().unwrap(),slots),
                WORKS if bay.is_some()=>{let x=bay.as_ref().unwrap();(x,x.quantity)},
                HOME if units>0=>(hit,units),
                _=>continue,
            };
            if order.as_ref().is_some_and(|o|o.battle!=trigger.battle || o.asset!=trigger.asset){continue;}
            let parcel=if kind==WORKS{
                if !self.bay_assent(trigger,day){continue;}
                let Some(parcel)=self.funded_bay(trigger,owner) else{continue};
                Some(parcel)
            }else{None};
            let mut j=Job{owner:owner.into(),center:center.into(),market:market.clone(),day,hit:trigger.clone(),
                assent:if kind==WORKS{self.technology_v2.rebuilding.permits.get(&trigger.asset).cloned()}else{None},
                kind,n,rate,candidates,prioritized:ranked,order:order.clone()};
            let key=j.key();
            if self.ledger.has_payment_batch(&key){continue;}
            while j.n>0{
                let lots=j.materials();
                let cost=lots.iter().try_fold(0i64,|s,&(g,q)|{
                    if self.org_registry.allocation.stopped(owner,g){return None;}
                    s.checked_add(self.macro_economy.construction_input_quote(&unit,center,g,q).ok().filter(|&c|c>0)?)
                });
                let wage=rate.checked_mul(j.hours());
                if j.hours() as f64>hours || cost.zip(wage).is_none_or(|(m,w)|
                    w>worker_room || m>seller_room || m>cap || w>cap-m){
                    if kind==WORKS{break;}
                    j.n-=1;
                    continue;
                }
                let pay=wage.unwrap();
                let ids=lots.iter().map(|(g,_)|format!("{key}:{g}")).collect::<Vec<_>>();
                let wage_key=format!("{key}:wage");
                let ledger=&mut self.ledger;
                self.macro_economy.purchase_construction_inputs(&unit,center,&lots,|prices|{
                    let mut legs=prices.iter().zip(&lots).zip(&ids).map(|((&amount,&(g,_)),id)|
                        PaymentLeg{id,from:&payer,to:&seller,amount,kind:"goods",reference:g}).collect::<Vec<_>>();
                    legs.push(PaymentLeg{id:&wage_key,from:&payer,to:&worker,amount:pay,kind:"wage",reference:&trigger.asset});
                    ledger.with_market_seller(&market,|l|l.batch_payment(&key,&legs,minute,&BTreeMap::new()))
                })?;
                match kind{
                    HOME=>h.repair(u64::from(j.n)),
                    RAIL=>{
                        self.transport.complete_land_repair(&trigger.asset,j.n);
                        self.technology_v2.rebuilding.reopened=true;
                    }
                    _=>{
                        let at=ClockSnapshot{total_minutes:minute,minute_remainder:minute%60,subminute_millis:0};
                        if !self.repair_parcel_at(parcel.as_ref().unwrap(),trigger.at,at){
                            return Err(invalid("厂房受损时点已改变"));
                        }
                        self.technology_v2.rebuilding.bays.remove(&trigger.asset);
                        self.technology_v2.rebuilding.permits.remove(&trigger.asset);
                    }
                }
                let spent=(pay+cost.unwrap(),j.hours());
                self.technology_v2.rebuilding.orders.remove(&d);
                self.note_rebuilding_payment(j);
                return Ok(spent);
            }
        }
        Ok((0,0))
    }
    pub(in crate::formal_bootstrap) fn take_reopened_tracks(&mut self)->bool{
        std::mem::take(&mut self.technology_v2.rebuilding.reopened)
    }

    fn recovering_track(&self,h:&Hit,gov:&str)->bool{
        let net=self.transport.network();
        let Some(e)=net.segment(&h.asset) else{return false};
        !e.prototype_only && e.mode==TransportMode::Rail && self.domestic_war_track(&h.asset,gov)
            && [&e.from,&e.to].into_iter().all(|s|self.administrative_opening.station_district(net,s)
                .is_some_and(|d|self.rebuilding_authority(d,gov)))
    }

    pub(in crate::formal_bootstrap) fn observe_track_repair(&mut self,edge:&str,center:&str,gov:&str,
        d:AdminId,day:i64,n:u32,rate:i64){
        let b=&self.technology_v2.rebuilding;
        let Some(h)=b.track.get(edge) else{return};
        if h.d!=d || h.quantity<n || !self.recovering_track(h,gov) || !self.closed_battle(h){return;}
        let node=&self.macro_economy.local[center];
        let housing=node.housing.as_ref().and_then(|v|v.districts.get(&d)).is_some_and(|s|s.repair_needed()>0);
        let j=Job{owner:gov.into(),day,center:center.into(),hit:h.clone(),market:self.macro_economy.markets()[&node.unit].id.clone(),
            kind:RAIL,n,rate,candidates:(u8::from(housing)<<HOME)|(1<<RAIL),prioritized:false,order:None,assent:None};
        self.note_rebuilding_payment(j);
    }

    fn closed_battle(&self,h:&Hit)->bool{
        self.land_battle_record().is_some_and(|b|b.id==h.battle && b.ended_minute.is_some())
            || self.historic_battle_id(h.battle)
    }
    fn note_rebuilding_payment(&mut self,j:Job){
        self.observe_repair_order(&j);
        let b=&mut self.technology_v2.rebuilding;
        if j.candidates.count_ones()>=2{b.first.entry(j.owner.clone()).or_insert_with(||j.clone());}
        if j.prioritized || j.kind==WORKS && b.last.get(&j.owner).is_none_or(|v|!v.prioritized){
            b.last.insert(j.owner.clone(),j);
        }
    }

    pub(in crate::formal_bootstrap) fn rebuilding_study(&self,owner:&str,day:i64,live:bool)->bool{
        let b=&self.technology_v2.rebuilding;
        let Some(r)=b.first.get(owner).filter(|r|r.day<=day) else{return false};
        if !live{return true;}
        let key=r.key();
        self.ledger.has_payment_batch(&key) && !self.ledger.disputed(&format!("{key}:wage"))
            && r.materials().iter().all(|(g,_)|!self.ledger.disputed(&format!("{key}:{g}")))
            && b.bays.values().chain(b.track.values()).any(|h|self.rebuilding_authority(h.d,owner) && self.closed_battle(h)
                && self.available_repairs(h.d,owner).into_iter().flatten().count()>0)
    }

    fn available_repairs(&self,d:AdminId,gov:&str)->[Option<Hit>;2]{
        let b=&self.technology_v2.rebuilding;
        if !self.rebuilding_authority(d,gov){return [None,None];}
        let rail=b.track.values().find(|h|h.d==d && self.closed_battle(h) && self.recovering_track(h,gov)
            && self.transport.rail_repair_queue().contains_key(&h.asset)).cloned();
        let bay=b.bays.values().find(|h|h.d==d && self.closed_battle(h) && self.funded_bay(h,gov).is_some()).cloned();
        [rail,bay]
    }

    pub(in crate::formal_bootstrap) fn close_rebuilding_shift(&mut self,day:i64){
        self.technology_v2.rebuilding.waiting.retain(|_,j|day-j.day<=PERIOD);
        let b=&self.technology_v2.rebuilding;
        if b.track.is_empty() && b.bays.is_empty() && b.orders.is_empty() && b.permits.is_empty(){return;}
        let discard=b.bays.iter().filter_map(|(firm,h)|{
            let p=self.construction_records().find(|r|r.phase()==ConstructionPhase::Completed
                && r.economy.as_ref().is_some_and(|e|e.plant.firm()==*firm));
            p.is_none_or(|r|!self.city_parcel_is_damaged(&r.project.parcel)
                || self.city_parcel_battle_event(&r.project.parcel).is_none_or(|e|e.at!=h.at)).then(||firm.clone())
        }).collect::<Vec<_>>();
        let b=&mut self.technology_v2.rebuilding;
        for k in discard{b.bays.remove(&k);}
        b.orders.retain(|_,o|day-o.day<=PERIOD);
        b.permits.retain(|_,o|day-o.day<=PERIOD);
        b.track.retain(|e,_|self.transport.rail_repair_queue().contains_key(e));
    }
    pub(in crate::formal_bootstrap) fn note_war_track(&mut self,d:AdminId,asset:&str,missing:u32){
        let Some(battle)=self.land_battle_record().map(|b|b.id) else{return};
        self.technology_v2.rebuilding.waiting.remove(asset);
        self.technology_v2.rebuilding.track.insert(asset.into(),Hit{d,battle,at:self.clock.snapshot(),
            asset:asset.into(),kind:RAIL,quantity:missing,protected:0});
    }

    pub(in crate::formal_bootstrap) fn note_war_bay(&mut self,parcel:&CityParcel){
        let Some(battle)=self.land_battle_record().map(|b|b.id) else{return};
        let at=self.clock.snapshot();
        let hit=self.construction_records().find_map(|r|{
            if r.phase()!=ConstructionPhase::Completed || &r.project.parcel!=parcel
                || !self.construction_funding(r)?.1{return None;}
            let p=&r.economy.as_ref()?.plant;
            let mut protected=self.enterprises.industry_daily_batches.get(&p.firm()).copied().unwrap_or(0);
            if let Some((center,_))=self.administrative_market_book().and_then(|m|m.districts.get(&p.district_id)){
                if self.macro_economy.local.contains_key(center){
                    for (good,&q) in p.outputs.iter().filter(|(_,q)|**q>0){
                        protected=protected.max(self.macro_economy.commission_batches(center,good,q));
                    }
                }
            }
            Some(Hit{d:p.district_id,battle,at,asset:p.firm(),kind:WORKS,quantity:r.project.footprint_m2.min(36),protected})
        });
        if let Some(hit)=hit{self.technology_v2.rebuilding.bays.insert(hit.asset.clone(),hit);}
    }

    fn rebuilding_authority(&self,d:AdminId,gov:&str)->bool{
        self.fiscal_district_owner(d)==Some(gov) && self.administration().get(d).is_some_and(|s|
            !s.contested && s.occupation!=crate::administrative::Occupation::Occupied)
    }

    fn funded_bay(&self,h:&Hit,gov:&str)->Option<CityParcel>{
        let r=self.construction_records().find(|r|r.phase()==ConstructionPhase::Completed
            && r.economy.as_ref().is_some_and(|e|e.plant.firm()==h.asset))?;
        let plant=&r.economy.as_ref()?.plant;
        let sponsor=&r.project.organization;
        let parcel=&r.project.parcel;
        let (payer,public,_)=self.construction_funding(r)?;
        let (operator,firm,_)=self.industrial_principal(plant)?;
        if !public || payer!=gov || firm!=h.asset || operator!=plant.organization()
            || !self.rebuilding_authority(h.d,gov) || self.ledger.disputed(&r.project.id)
            || self.proprietor(self.org_registry.reporting_row(&operator)?).as_ref()!=Some(sponsor)
            || !self.repair_report_matches(parcel,h.at,h.battle){return None;}
        Some(parcel.clone())
    }

    // No private-site shutdown from a public subsidy. A directly held
    // public bay loses at most one new batch above its prior actual run.
    pub(in crate::formal_bootstrap) fn damaged_bay_protected_batches(&self,firm:&str)->Option<i64>{
        let h=self.technology_v2.rebuilding.bays.get(firm)?;
        let owner=self.fiscal_district_owner(h.d)?;
        self.funded_bay(h,owner)?;
        let p=self.enterprises.construction.plant(firm)?;
        let sponsor=self.proprietor(self.org_registry.reporting_row(&p.organization())?)?;
        let public=sponsor==owner || self.proprietor(self.org_registry.reporting_row(&sponsor)?).as_deref()==Some(owner);
        public.then_some(h.protected)
    }
}
