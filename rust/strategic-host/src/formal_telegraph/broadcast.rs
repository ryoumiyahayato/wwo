//! A studio and a portable group receiver use one fitted exchange.
//! The dated paid watch powers the following evening only. An idle receiver
//! is not evidence that anyone listened.
use super::*;
#[path="relay.rs"]
pub(super) mod relay;
const LOCAL:&str="radio_broadcasting";

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Studios {
    #[serde(skip_serializing_if="relay::Relays::empty")]
    pub(super) relays:relay::Relays,
    plant:BTreeMap<String,Shift>,
    watches:BTreeMap<String,Vec<Shift>>,
}
impl Studios{
    pub(super) fn empty(&self)->bool{self.relays.empty() && self.plant.is_empty() && self.watches.is_empty()}
    pub(super) fn log(&mut self,center:String,w:Shift){
        if w.step==Stage::Studio{self.plant.insert(center,w);}
        else{self.watches.entry(center).or_default().push(w);}
    }
}
fn clean(s:&Site,w:&Shift,l:&Ledger)->bool{
    let b=s.batch(w.day);
    !l.disputed(&b) && !l.disputed(&format!("{b}:pay")) && w.step.lots().iter().all(|(g,_)|!l.disputed(&format!("{b}:{g}")))
}
impl InitialWorld{
    pub(super) fn studio_base(&self,r:&Station,day:i64)->bool{
        let s=&r.site;
        let Some(book)=self.administrative_market_book() else{return false};
        r.work.len()==ORDER.len() && r.work.last().is_some_and(|w|w.day<day)
            && self.fiscal_district_owner(s.district)==Some(s.owner.as_str())
            && self.administration().get(s.district).is_some_and(|a|!a.contested)
            && book.pool_markets.get(&s.pool)==Some(&s.center)
            && book.fixed_residence_district(&s.pool)==Some(s.district)
            && self.macro_economy.local.get(&s.center).and_then(|r|self.macro_economy.markets().get(&r.unit)).is_some_and(|m|m.id==s.market)
            && self.technology_known_by(&s.owner,"thermionic_triode",day-1) && r.clean(&self.ledger)
    }
    pub(in crate::formal_bootstrap) fn studio_study_site(&self,gov:&str)->bool{
        let day=self.clock.current_day();
        day>0 && self.clock.current_date().year>=1920 && self.telegraph.phones.stations.values().any(|r|{
            let s=&r.site;
            s.owner==gov && self.studio_base(r,day+1) && self.local_utility_shift(&s.center,day)
                && self.phone_staff(&s.pool,day+1,3) && self.phone_offer(s,Stage::Studio,day+1,false).is_some()
                && (self.local_air_copy(&s.center,day,false) || self.broadcast_pilot(&s.center))
        })
    }
    pub(in crate::formal_bootstrap) fn local_transmitter(&self,center:&str)->Option<&str>{
        let n=&self.telegraph.phones;
        let r=n.stations.get(center)?;
        let w=n.air.plant.get(center)?;
        (self.studio_base(r,self.clock.current_day()+1) && clean(&r.site,w,&self.ledger)).then_some(r.site.owner.as_str())
    }
    pub(super) fn broadcast_step(&self,r:&Station,day:i64)->Option<Stage>{
        let s=&r.site;
        if !self.studio_base(r,day) || !self.technology_known_by(&s.owner,LOCAL,day-1){return None;}
        let step=if let Some(w)=self.telegraph.phones.air.plant.get(&s.center){
            if w.day>=day || !clean(s,w,&self.ledger) || !self.local_air_copy(&s.center,day,true){return None;}
            Stage::Broadcast
        }else{
            if !self.local_air_copy(&s.center,day,false){return None;}
            Stage::Studio
        };
        self.phone_staff(&s.pool,day,step.crew()).then_some(step)
    }
    pub(super) fn reserve_studios(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>){
        if self.telegraph.phones.stations.is_empty() || crate::calendar::date_at_day(day-1).0<1920{return;}
        self.telegraph.phones.air.watches.retain(|_,v|{v.retain(|w|day-w.day<=8);!v.is_empty()});
        let n=&self.telegraph.phones;
        let mut busy=n.reserved.iter().map(|(s,_)|s.owner.clone()).collect::<BTreeSet<_>>();
        let mut add=Vec::new();
        for r in n.stations.values(){
            let s=&r.site;
            let permit=n.permits.get(&s.owner);
            if busy.contains(&s.owner) || n.occupied.contains(&s.pool) || self.yard_shifts().any(|p|p==&s.pool)
                || !self.phone_authority(&s.owner,permit,day) || !self.local_utility_shift(&s.center,day-1){continue;}
            let Some(t)=self.broadcast_step(r,day) else{continue};
            let Some((_,_,cost))=self.phone_offer(s,t,day,false) else{continue};
            if permit.is_some_and(|p|p.site!=*s || t!=p.step || cost>p.limit){continue;}
            let Some(i)=local.get_mut(&s.center) else{continue};
            let h=t.hours() as f64;
            if i.resources.combine_drivers.contains(&s.pool) || !(i.people*i.classes[0]>=t.crew() as f64)
                || !i.hours.is_finite() || i.hours<h{continue;}
            let Some(hours)=i.resources.district_budget(s.district).filter(|a|a.is_finite() && **a>=h) else{continue};
            *hours-=h;i.hours-=h;
            busy.insert(s.owner.clone());
            add.push((s.clone(),t));
        }
        for (s,t) in add{
            self.telegraph.phones.occupied.insert(s.pool.clone());
            self.telegraph.phones.reserved.push((s,t));
        }
    }
    pub(in crate::formal_bootstrap) fn recorded_air_shift(&self,center:&str,day:i64)->bool{
        self.telegraph.phones.air.watches.get(center).is_some_and(|v|v.iter().any(|w|w.day==day))
    }
    pub(in crate::formal_bootstrap) fn has_air_shift(&self,day:i64)->bool{
        self.telegraph.phones.air.watches.values().any(|v|v.last().is_some_and(|w|w.day==day))
    }
    pub(in crate::formal_bootstrap) fn air_shift_ready(&self,center:&str,day:i64)->bool{
        let n=&self.telegraph.phones;
        let Some(s)=n.stations.get(center) else{return false};
        self.local_transmitter(center).is_some() && n.air.watches.get(center)
            .and_then(|v|v.last()).is_some_and(|w|w.day==day && matches!(w.step,Stage::Broadcast|Stage::Uplink) && clean(&s.site,w,&self.ledger))
    }
    pub(super) fn broadcast_receipts(&self)->impl Iterator<Item=String>+'_{
        let n=&self.telegraph.phones;
        n.air.plant.iter().chain(n.air.watches.iter().flat_map(|(a,v)|v.iter().map(move|w|(a,w))))
            .filter_map(move|(a,w)|Some(format!("{}:pay",n.stations.get(a)?.site.batch(w.day))))
    }
    pub(super) fn validate_studios(&self)->io::Result<()>{
        let bad=||invalid("广播机组、实训站址或供电工资联不符");
        let n=&self.telegraph.phones;
        let now=self.clock.current_day();
        if n.air.plant.keys().any(|a|!n.stations.contains_key(a)) || !self.valid_relays() || n.air.watches.keys().any(|a|!n.air.plant.contains_key(a)){return Err(bad());}
        for (a,plant) in &n.air.plant{
            let station=n.stations.get(a).filter(|s|s.work.len()==ORDER.len()).ok_or_else(bad)?;
            let s=&station.site;
            let mut prev=station.work.last().ok_or_else(bad)?.day;
            for (step,w) in std::iter::once((Stage::Studio,plant)).chain(n.air.watches.get(a).into_iter().flatten().map(|w|(Stage::Broadcast,w))){
                if w.day<=prev || w.day>now || step==Stage::Broadcast && now-w.day>9
                    || !self.technology_known_by(&s.owner,LOCAL,w.day-1)
                    || !(step==Stage::Broadcast && self.logged_relay(a,w.day)) && self.checked_phone_bill(s,w,step,&s.reference(step)).is_none_or(|bill|
                        w.permit.as_ref().is_some_and(|p|p.site!=*s || p.step!=step || p.signer.is_empty()
                            || p.signed<0 || p.signed>=w.day || w.day-p.signed>28 || !(bill..=MAX_AMOUNT).contains(&p.limit)
                            || !self.technology_known_by(&s.owner,LOCAL,p.signed))){return Err(bad());}
                prev=w.day;
            }
        }
        Ok(())
    }
    pub(super) fn studio_permit(&self,p:&Permit)->bool{
        let n=&self.telegraph.phones;
        matches!(p.step,Stage::Studio|Stage::Broadcast)
            && n.stations.get(&p.site.center).is_some_and(|s|s.site==p.site && s.work.len()==ORDER.len())
            && n.air.plant.contains_key(&p.site.center)==(p.step==Stage::Broadcast)
            && self.technology_known_by(&p.site.owner,LOCAL,p.signed)
    }
    pub(super) fn studio_menu(&self,gov:&str)->Vec<(String,String,Option<Permit>)>{
        let mut rows=vec![];
        let day=self.clock.current_day();
        for r in self.telegraph.phones.stations.values().filter(|r|r.site.owner==gov){
            let s=&r.site;
            if self.telegraph.phones.air.plant.contains_key(&s.center){
                let heard=self.heard_local_air(&s.center).map(|(d,count)|format!(" · 第{d}日晚实到{count}人")).unwrap_or_default();
                rows.push((String::new(),format!("{} 广播收发机组已装{heard}",s.center),None));
            }
            let Some(step)=self.broadcast_step(r,day+1) else{continue};
            let Some((_,_,limit))=self.phone_offer(s,step,day+1,false) else{continue};
            rows.push((format!("air:{}:{day}:{limit}",s.reference(step)),format!("{} · {} · {}人各8小时 · 单班上限{limit}分，28日有效，人员缺席不补播",s.center,step.label(),step.crew()),
                Some(Permit{link:None,site:s.clone(),step,signed:day,signer:self.player.clone(),limit})));
        }
        rows
    }
    pub(in crate::formal_bootstrap) fn broadcast_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        let charter="public_broadcasting_charters";
        if !out.has(LOCAL) && !out.has(relay::RELAY) && !out.has(charter){return;}
        if let Some(d)=self.public_air_since(owner,self.clock.current_day()){
            out.signed(charter,d,owner,"议决保留地方编辑时段，公开工资及纸电");
            for (a,v) in &self.telegraph.phones.air.watches{
                if self.telegraph.phones.stations.get(a).is_none_or(|r|r.site.owner!=owner){continue;}
                if let Some(w)=v.iter().rev().find(|w|w.day>d && w.permit.as_ref().is_none_or(|p|p.signed>d)){
                    out.used(charter,w.day,a.as_str(),w.rate*w.step.hours()+w.prices.iter().sum::<i64>(),"分公示班款");
                }
            }
        }
        for (a,w) in &self.telegraph.phones.air.plant{
            if self.telegraph.phones.stations.get(a).is_none_or(|r|r.site.owner!=owner){continue;}
            if let Some((day,b,n))=self.heard_relay(a){out.used(relay::RELAY,day,format!("{a} → {b}"),n,"异地听众");}
            out.installed(LOCAL,w.day,a.as_str(),"广播台和移动共听接收机");
            if let Some((day,n))=self.heard_local_air(a){out.used(LOCAL,day,a.as_str(),n,"人");}
        }
    }
}
