//! Two named postal authorities clear a return flight. Papers remain
//! unsold until the flight settles. A prior sale cancels the offer.
use super::*;
use crate::transport::map_data::distance_km;
#[path="foreign/orders.rs"]
mod orders;
#[path="foreign/practice.rs"]
mod practice;
#[path="foreign/settle.rs"]
mod settle;
#[path="foreign/history.rs"]
mod history;
#[path="foreign/control.rs"]
pub(super) mod control;

pub(super) const AGREEMENT:&str="international_postal_agreements";
#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Book{
    offers:Vec<Manifest>,paid:Vec<Exchange>,
    #[serde(skip_serializing_if="BTreeMap::is_empty")]
    practice:BTreeMap<String,BTreeMap<String,Vec<practice::Observation>>>,
    #[serde(skip)]
    pub(super) booked:Vec<Exchange>,
}
impl Book{
    pub(super) fn empty(&self)->bool{self.offers.is_empty() && self.paid.is_empty() && self.practice.is_empty()}
}
#[derive(Clone,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
struct Signature{day:i64,signer:Option<String>,cap:i64}
#[derive(Clone,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
struct Manifest{
    #[serde(default,skip_serializing_if="Option::is_none")]
    control:Option<control::Clearance>,
    sites:[Location;2],opened:i64,km:u16,common:bool,
    // One copy from each origin. Each reader pays the sending post.
    rates:[i64;2],bags:[MailBag;2],signed:[Option<Signature>;2],
}
#[derive(Clone,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Exchange{
    #[serde(default,skip_serializing_if="Option::is_none")]
    duty:Option<control::Duty>,
    terms:Manifest,day:i64,wages:[i64;2],costs:Vec<i64>,
    // Wheels up, inbound delivery, return delivery. Both legs post at midnight.
    movements:[i64;3],
    oil:Option<(String,String,i64)>,
}
impl Manifest{
    fn position(&self,gov:&str)->Option<usize>{self.sites.iter().position(|s|s.owner==gov)}
    fn task(&self)->Task{Civil(Job::Run(1,self.km))}
    fn movements(&self,day:i64)->[i64;3]{
        let leave=(day-1)*DAY+if self.control.is_some(){825}else{540};
        let leg=(i64::from(self.km)*60+89)/90;
        [leave,leave+leg,leave+leg*2+30]
    }
    fn hours(&self,i:usize)->[i64;4]{self.shift_hours(i)}
    fn due(&self)->Option<i64>{
        let signed=self.signed[0].as_ref()?.day.max(self.signed[1].as_ref()?.day);
        // Without a common tariff the receiving post checks the two
        // tariffs before the consignment can enter the next day's flight.
        Some(signed+if self.common{1}else{2})
    }
    fn active(&self,day:i64)->bool{
        self.bags.iter().all(|a|a.issue>=0 && a.issue<=self.opened*DAY && day*DAY-a.issue<7*DAY)
    }
    fn key(&self)->String{
        let [a,b]=&self.sites;
        format!("exchange:{}:{}:{}:{}:{}:{}:{}",a.works,b.works,self.opened,self.common,
            self.bags[0].reference(),self.bags[1].reference(),self.km)+&self.clearance_terms()
    }
}
impl Exchange{
    fn batch(&self)->String{format!("air-post:{}:{}:{}",self.terms.sites[0].works,self.terms.sites[1].works,self.day)}
    pub(super) fn crews(&self)->impl Iterator<Item=(&String,[i64;4])>{
        self.terms.sites.iter().chain(self.terms.alternate()).enumerate().map(move |(i,s)|(&s.pool,self.terms.hours(i)))
    }
    fn labor(&self,i:usize)->i64{
        let [a,b,c,h]=self.terms.hours(i);
        (a+b+c)*h*self.wages[i]
    }
    fn charge(&self,i:usize)->i64{
        if i==1{return self.labor(1).saturating_add(self.duty.as_ref().map_or(0,|d|d.charge()));}
        self.costs.iter().fold(self.labor(0),|v,n|v.saturating_add(*n))
            .saturating_add(self.oil.as_ref().map_or(0,|v|v.2))
    }
}
impl InitialWorld{
    fn international_route(&self,a:&Field,b:&Field,day:i64)->Option<u16>{
        let (s,r)=(&a.site,&b.site);
        if s.owner==r.owner || !a.has_job(Job::Build(1,18)) || !b.flew()
            || !a.clear(&self.ledger) || !b.clear(&self.ledger){return None;}
        let points=[site::point(s.strip[0]),site::point(r.strip[0])];
        let km=distance_km(points[0],points[1]).ceil() as u16;
        if !(1..=180).contains(&km) || km>90 && !a.has_job(Job::File){return None;}
        let book=self.administrative_market_book()?;
        for t in [s,r]{
            if !self.diplomatic_mandate(&t.owner) || self.supply_controller(t.d)!=Some(&t.owner)
                || self.jurisdiction_controller(t.d)!=Some(&t.owner)
                || book.pool_markets.get(&t.pool)!=Some(&t.center) || book.fixed_residence_district(&t.pool)!=Some(t.d)
                || self.org_registry.allocation.stopped(&t.owner,"machinery"){return None;}
        }
        let ids=self.administrative_opening.districts_on_alignment(&points)?;
        if !ids.contains(&s.d) || !ids.contains(&r.d) || ids.into_iter().any(|d|{
            let gov=self.jurisdiction_controller(d);
            (gov!=Some(&s.owner) && gov!=Some(&r.owner)) || self.supply_controller(d)!=gov
                || self.administration().get(d).is_none_or(|v|v.contested)
        }) || !self.rail_concession_permitted(&s.owner,&r.owner) || !self.rail_concession_permitted(&r.owner,&s.owner)
            || !self.technology_known_by(&s.owner,civil::MAIL,day){return None;}
        Some(km)
    }
    pub(in crate::formal_bootstrap) fn foreign_spent(&self,id:&str,day:i64)->i64{
        self.technology_v2.air.foreign.paid.iter().rev().take_while(|q|q.day>day-7)
            .flat_map(|q|&q.terms.bags).filter(|a|a.reader_org==id)
            .fold(0i64,|v,a|v.saturating_add(a.price).saturating_add(a.fee))
    }
    pub(in crate::formal_bootstrap) fn foreign_reading_quote(&self,id:&str)->Option<i64>{
        let f=&self.technology_v2.air.fields;
        if f.len()<2{return None;}
        let place=&self.organization(id)?.place;
        let day=self.clock.current_day();
        let b=f.values().find(|b|b.site.center.strip_prefix("market:center:")==Some(place.as_str()) && b.flew())?;
        f.values().find_map(|a|{
            self.international_route(a,b,day).or_else(||self.international_route(b,a,day))?;
            let rate=self.post_rate(&a.site,day)?;
            let paper=self.foreign_copy(a.site.center.strip_prefix("market:center:")?,place,day,rate,Some(id))?;
            paper.price.checked_add(rate)
        })
    }
    fn post_rate(&self,s:&Location,day:i64)->Option<i64>{
        self.macro_economy.local.get(&s.center)?.paid_sector_work(day*DAY)[1].0.filter(|v|(1..=1_000_000).contains(v))
    }
}
