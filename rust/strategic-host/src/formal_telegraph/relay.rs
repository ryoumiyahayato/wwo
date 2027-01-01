//! Domestic simulcast. A booked business call has priority. Each studio
//! pays for its own operator and current, even if the other end fails.
use super::*;
pub(super) const RELAY:&str="national_broadcast_network";
#[derive(Clone,Serialize,Deserialize,Debug,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct Link {
    pub(in super::super) edge:String,
    pub(in super::super) from:String,
    pub(in super::super) to:String,
    pub(in super::super) caps:[i64;2],
}
impl Link{
    pub(in super::super) fn reference(&self,s:&Site,t:Stage)->String{
        format!("{}|{}|{}|{}|{}|{}",s.reference(t),self.edge,self.from,self.to,self.caps[0],self.caps[1])
    }
    fn total(&self)->Option<i64>{
        if self.caps.iter().any(|c|!(1..=MAX_AMOUNT).contains(c)){return None;}
        self.caps[0].checked_add(self.caps[1]).filter(|&v|v<=MAX_AMOUNT)
    }
    fn sides(&self)->[(&str,Stage);2]{[(&self.from,Stage::Uplink),(&self.to,Stage::Downlink)]}
}
#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(in super::super) struct Relays{
    turns:BTreeMap<String,Vec<(i64,Link)>>,
    #[serde(skip)] plans:BTreeMap<String,(Link,Option<Permit>)>,
}
impl Relays{
    pub(super) fn empty(&self)->bool{self.turns.is_empty()}
    pub(in super::super) fn record(&mut self,center:&str,day:i64){
        let Some((link,_))=self.plans.remove(center) else{return};
        let v=self.turns.entry(link.from.clone()).or_default();
        if v.last().is_none_or(|(d,_)|*d!=day){v.push((day,link));}
    }
    fn get(&self,center:&str,day:i64)->Option<&Link>{
        self.turns.values().flatten().find_map(|(d,l)|(*d==day && (l.from==center || l.to==center)).then_some(l))
    }
}
impl InitialWorld{
    fn network_options(&self,gov:&str,day:i64,automatic:bool)->Vec<Link>{
        let n=&self.telegraph.phones;
        let mut rows=vec![];
        if n.air.plant.len()<2 || crate::calendar::date_at_day(day-1).0<1927{return rows;}
        for (edge,ends) in self.free_air_lines(gov,day){
            for i in [0,1]{
                let (a,b)=(&ends[i],&ends[1-i]);
                if ![a,b].iter().all(|k|n.air.plant.get(*k).is_some_and(|w|w.day<day)
                    && self.local_transmitter(k)==Some(gov) && self.local_utility_shift(k,day-1)){continue;}
                let s=&n.stations[a].site;
                let t=&n.stations[b].site;
                if s.pool==t.pool || !self.phone_staff(&s.pool,day,Stage::Uplink.crew())
                    || !self.phone_staff(&t.pool,day,Stage::Downlink.crew())
                    || !(self.network_copy(a,b,day,automatic)
                        || !automatic && self.broadcast_pilot(a) && self.broadcast_pilot(b)){continue;}
                let Some((_,_,x))=self.phone_offer(s,Stage::Uplink,day,false) else{continue};
                let Some((_,_,y))=self.phone_offer(t,Stage::Downlink,day,false) else{continue};
                let link=Link{edge:edge.clone(),from:a.clone(),to:b.clone(),caps:[x,y]};
                let Some(total)=link.total() else{continue};
                let payer=format!("account:treasury:{gov}");
                let unpaid=i64::try_from(self.wages.unpaid_for(&payer)).unwrap_or(i64::MAX);
                let free=self.discretionary_cash(gov).saturating_sub(unpaid);
                if total<=if self.player_directs(gov){free}else{free/28}
                    && self.ledger.opening_cash_available(&payer).unwrap_or(0)>=total{rows.push(link);}
            }
        }
        rows
    }
    pub(in crate::formal_bootstrap) fn relay_study_site(&self,gov:&str)->bool{
        let day=self.clock.current_day();
        self.technology_known_by(gov,LOCAL,day) && self.technology_known_by(gov,TECH,day)
            && !self.network_options(gov,day+1,false).is_empty()
    }
    pub(in super::super) fn relay_menu(&self,gov:&str,day:i64)->Vec<(String,String,Option<Permit>)>{
        if !self.technology_known_by(gov,RELAY,day) || self.local_evening(gov,day+1,None){return vec![];}
        self.network_options(gov,day+1,true).into_iter().filter_map(|l|{
            let site=self.telegraph.phones.stations.get(&l.from)?.site.clone();
            let limit=l.total()?;
            Some((format!("relay:{}:{day}",l.reference(&site,Stage::Uplink)),
                format!("{} → {} 联播 · 占两地晚间时段与专线 {} · 各3人8小时、纸1电9 · 上限 {} + {} 分，28日内一次，单端履职照付",l.from,l.to,l.edge,l.caps[0],l.caps[1]),
                Some(Permit{site,step:Stage::Uplink,signed:day,signer:self.player.clone(),limit,link:Some(l)})))
        }).collect()
    }
    pub(in super::super) fn relay_permit(&self,p:&Permit)->bool{
        p.step==Stage::Uplink && p.link.as_ref().is_some_and(|l|l.total()==Some(p.limit)
            && p.site.center==l.from && self.technology_known_by(&p.site.owner,RELAY,p.signed)
            && self.air_line_matches(&l.edge,&l.from,&l.to,p.signed+1,false)
            && l.sides().iter().all(|(a,_)|self.telegraph.phones.air.plant.get(*a).is_some_and(|w|w.day<=p.signed)))
    }
    pub(in super::super) fn reserve_relays(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>){
        let n=&mut self.telegraph.phones;
        n.air.relays.plans.clear();
        n.air.relays.turns.retain(|_,v|{v.retain(|(d,_)|day-*d<=8);!v.is_empty()});
        if n.air.plant.len()<2 || crate::calendar::date_at_day(day-1).0<1927{return;}
        let governments=n.air.plant.keys().filter_map(|a|n.stations.get(a).map(|s|s.site.owner.clone())).collect::<BTreeSet<_>>();
        for gov in governments{
            let n=&self.telegraph.phones;
            let permit=n.permits.get(&gov).cloned();
            if self.local_evening(&gov,day,permit.as_ref()) || !self.technology_known_by(&gov,RELAY,day-1) || n.reserved.iter().any(|(s,_)|s.owner==gov)
                || !self.phone_authority(&gov,permit.as_ref(),day)
                || permit.as_ref().is_some_and(|p|!self.relay_permit(p)){continue;}
            let Some(mut link)=self.network_options(&gov,day,true).into_iter().find(|l|{
                permit.as_ref().is_none_or(|p|p.link.as_ref().is_some_and(|signed|signed.edge==l.edge
                    && signed.from==l.from && signed.to==l.to && (0..2).all(|i|l.caps[i]<=signed.caps[i])))
                && l.sides().iter().all(|&(a,t)|{
                    let s=&n.stations[a].site;
                    let Some(i)=local.get_mut(a) else{return false};
                    let h=t.hours() as f64;
                    !self.yard_shifts().any(|p|p==&s.pool) && !n.occupied.contains(&s.pool)
                        && !i.resources.combine_drivers.contains(&s.pool) && i.people*i.classes[0]>=t.crew() as f64
                        && i.hours.is_finite() && i.hours>=h && i.resources.district_budget(s.district).is_some_and(|v|v.is_finite() && *v>=h)
                })
            }) else{continue};
            if let Some(l)=permit.as_ref().and_then(|p|p.link.clone()){link=l;}
            let n=&mut self.telegraph.phones;
            for (a,t) in link.sides(){
                let s=n.stations[a].site.clone();
                let i=local.get_mut(a).unwrap();
                *i.resources.district_budget(s.district).unwrap()-=t.hours() as f64;
                i.hours-=t.hours() as f64;
                n.air.relays.plans.insert(a.into(),(link.clone(),permit.clone()));
                n.occupied.insert(s.pool.clone());
                n.reserved.push((s,t));
            }
        }
    }
    pub(in super::super) fn planned_relay(&self,s:&Site,t:Stage,day:i64)->Option<(Link,Option<Permit>)>{
        let (l,p)=self.telegraph.phones.air.relays.plans.get(&s.center)?;
        (self.phone_authority(&s.owner,p.as_ref(),day) && self.air_line_matches(&l.edge,&l.from,&l.to,day,true)
            && self.phone_staff(&s.pool,day,t.crew()) && self.network_copy(&l.from,&l.to,day,true)).then(||(l.clone(),p.clone()))
    }
}

impl InitialWorld{
    pub(super) fn valid_relays(&self)->bool{
        let n=&self.telegraph.phones;
        let mut seen=BTreeSet::new();
        n.air.relays.turns.iter().all(|(a,v)|!v.is_empty() && v.iter().all(|(d,l)|{
            let day=*d;
            let Some(r)=n.stations.get(a) else{return false};
            let gov=&r.site.owner;
            let now=self.clock.current_day();
            if a!=&l.from || !(1..=now).contains(&day) || now-day>9 || l.total().is_none()
                || !self.air_line_matches(&l.edge,&l.from,&l.to,day,false)
                || !self.technology_known_by(gov,RELAY,day-1){return false;}
            let mut paid=false;
            for (i,(center,t)) in l.sides().into_iter().enumerate(){
                if !seen.insert((day,center)) || n.air.plant.get(center).is_none_or(|w|w.day>=day){return false;}
                let Some(w)=n.air.watches.get(center).and_then(|v|v.iter().find(|w|w.day==day)) else{continue};
                let s=&n.stations[center].site;
                if self.checked_phone_bill(s,w,t,&l.reference(s,t)).is_none_or(|bill|bill>l.caps[i])
                    || w.permit.as_ref().is_some_and(|p|!self.relay_permit(p) || p.link.as_ref()!=Some(l)
                        || p.signer.is_empty() || p.site!=r.site || p.signed<0 || p.signed>=day || day-p.signed>28){return false;}
                paid=true;
            }
            paid
        }))
    }
    pub(super) fn logged_relay(&self,a:&str,day:i64)->bool{
        self.telegraph.phones.air.relays.get(a,day).is_some()
    }
    pub(in crate::formal_bootstrap) fn relay_destination(&self,a:&str,day:i64,live:bool)->Option<&str>{
        let n=&self.telegraph.phones;
        let l=n.air.relays.get(a,day)?;
        (l.from==a && self.air_line_matches(&l.edge,&l.from,&l.to,day,live)
            && l.sides().into_iter().all(|(center,t)|n.air.watches.get(center)
                .is_some_and(|v|v.iter().any(|w|w.day==day && w.step==t
                    && (!live || (self.local_transmitter(center).is_some() && clean(&n.stations[center].site,w,&self.ledger)))))))
            .then_some(l.to.as_str())
    }
}

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn recent_simulcast(&self,gov:&str)->bool{
        let n=&self.telegraph.phones;
        n.air.relays.turns.keys().any(|a|n.stations.get(a).is_some_and(|r|r.site.owner==gov)
            && self.heard_relay(a).is_some_and(|(d,_,_)|self.relay_destination(a,d,true).is_some()))
    }
    pub(in crate::formal_bootstrap) fn charter_equipment(&self,gov:&str)->bool{
        let n=&self.telegraph.phones;
        n.air.plant.len()>=2 && self.free_air_lines(gov,self.clock.current_day()+1).iter().any(|(_,ends)|
            ends.iter().all(|a|self.local_transmitter(a)==Some(gov)))
    }
    // One protected local evening in every two, including the first.
    // The original signed two-studio appropriation is not changed.
    fn local_evening(&self,gov:&str,day:i64,p:Option<&Permit>)->bool{
        self.public_air_since(gov,day).is_some_and(|d|(day-d)%2==1 && p.is_none_or(|q|q.signed>d))
    }
    pub fn published_radio_accounts(&self)->Vec<String>{
        let Some(a)=self.player_current_place().and_then(|p|self.market_center_at(p)) else{return vec![]};
        let n=&self.telegraph.phones;
        let Some(r)=n.stations.get(&a) else{return vec![]};
        let gov=&r.site.owner;
        n.air.watches.get(&a).into_iter().flatten().filter_map(|w|{
            let d=self.public_air_since(gov,w.day)?;
            if w.permit.as_ref().is_some_and(|p|p.signed<=d){return None;}
            let wage=w.rate*w.step.hours();
            let bill=w.prices.iter().sum::<i64>();
            Some(format!("{} · 第{}日 · {} · 财政实付工资{}分，纸电{}分 · {}",
                gov,w.day,w.step.label(),wage,bill,if clean(&r.site,w,&self.ledger){"已结"}else{"争议中"}))
        }).collect()
    }
}
