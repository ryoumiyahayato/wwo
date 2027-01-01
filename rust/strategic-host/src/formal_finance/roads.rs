//! Each road is a separate public contract, even on a railway alignment.
//! Old segments remain in service while their junction or pavement is built.
use super::*;
use crate::formal_clock::MINUTES_PER_DAY as DAY;
#[path="roads/sites.rs"]
mod sites;
#[path="roads/records.rs"]
mod records;
#[path="roads/checkout.rs"]
mod checkout;
#[path="roads/maintenance.rs"]
mod maintenance;
#[path="roads/bridges.rs"]
mod bridges;
#[path="roads/learning.rs"]
mod learning;
#[path="roads/orders.rs"]
mod orders;
use sites::Site;

const LINK:&str="interregional_highways";
const PAVE:&str="paved_trunk_roads";
const GOODS:[&str;3]=["lumber","machinery","cement"];
const LABEL:[&str;3]=["土路","跨区干线衔接","干线铺装"];

#[derive(Default,Deserialize,Serialize)]
#[serde(default,deny_unknown_fields)]
pub(in crate::formal_bootstrap::finance) struct Book {
    #[serde(default,skip_serializing_if="maintenance::Maintenance::empty")]
    maintenance:maintenance::Maintenance,
    #[serde(default,skip_serializing_if="bridges::Bridges::empty")]
    bridges:bridges::Bridges,
    contracts:BTreeMap<String,Vec<Work>>,
    orders:BTreeMap<String,Order>,
    #[serde(skip)]
    sites:std::sync::OnceLock<sites::Survey>,
}
#[derive(Clone,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Order {owner:String,grade:u8,issued:i64,limit:i64,at:usize}
#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Work {
    owner:String,grade:u8,at:usize,center:String,unit:String,market:String,
    tie:Option<String>,shifts:Vec<Shift>,hours:u32,
}
#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Shift {
    day:i64,hours:u32,rate:i64,paid:[i64;3],authorization:Option<(i64,i64)>,
    // Pre-binding saves have the entire invoice as their original batch id.
    #[serde(default)]
    bound:bool,
}
struct Bid {source:String,work:Work,shift:Shift,total:i64}

fn invoice(source:&str,grade:u8,day:i64)->String {format!("road-shift:{source}:{grade}:{day}")}
fn receipt(source:&str,grade:u8)->String {format!("public-road:{grade}:{source}")}
fn required(site:&Site,grade:u8)->u32 {
    // Game scale in paid crew-hours per commenced km. The last shift
    // of each contract is reserved for inspection, never for construction.
    site.metres.div_ceil(1000)*[80,40,120][usize::from(grade-1)]+8
}
fn quantities(grade:u8,hours:u32,inspection:bool)->[(&'static str,i64);3] {
    // kg per eight hours. Local earthwork uses wood for drainage, tools
    // and cement for culverts. The surfacing crew consumes concrete binder.
    let kg=if inspection {[1,1,1]} else {[[60,8,40],[40,20,140],[8,16,800]][usize::from(grade-1)]};
    std::array::from_fn(|i|(GOODS[i],kg[i]*i64::from(hours/8)))
}
impl Work {
    fn batch(&self,source:&str,s:&Shift)->String {
        if !s.bound {return invoice(source,self.grade,s.day);}
        let permit=s.authorization.map_or_else(||"auto".to_owned(),|(d,n)|format!("{d}:{n}"));
        format!("{}:{}:{}:{}:{}:{}:{}:{}",invoice(source,self.grade,s.day),self.at,self.center,
            self.tie.as_deref().unwrap_or("-"),s.hours,s.rate,permit,self.unit)
    }
    fn finished(&self,site:&Site)->bool {self.hours==required(site,self.grade)}
    fn clean(&self,l:&Ledger,source:&str)->bool {
        self.shifts.iter().all(|s|{
            let id=invoice(source,self.grade,s.day);
            !l.disputed(&self.batch(source,s)) && GOODS.into_iter().chain(["wage"]).all(|k|!l.disputed(&format!("{id}:{k}")))
        })
    }
}
impl Book {
    pub(in crate::formal_bootstrap::finance) fn empty(&self)->bool {
        self.contracts.is_empty() && self.orders.is_empty() && self.maintenance.empty() && self.bridges.empty()
    }
    pub(super) fn retain(&self,live:&mut crate::formal_ledger::Retention) {
        self.maintenance.retain(live);
        self.bridges.retain(live);
        for (edge,rows) in &self.contracts {
            for w in rows {live.ids.extend(w.shifts.iter().map(|s|w.batch(edge,s)));}
        }
    }
    fn last(&self,key:&str)->Option<&Work> {self.contracts.get(key)?.last()}
    fn grade(&self,s:&Site)->u8 {self.last(&s.source).map_or(1,|w|w.grade+u8::from(w.finished(s)))}
}
impl InitialWorld {
    pub(in crate::formal_bootstrap) fn housing_road(&self,gov:&str,d:AdminId,day:i64,chosen:Option<&str>)->Option<String>{
        self.finance.roads.contracts.iter().find_map(|(key,rows)|{
            if chosen.is_some_and(|id|id!=key) {return None;}
            let s=self.road_sites().get(key)?;
            let w=rows.first()?;
            (s.districts.contains(&d) && w.finished(s) && w.shifts.last()?.day<day
                && self.road_owner(s)==Some(gov) && self.road_operating(s) && w.clean(&self.ledger,key)).then(||key.clone())
        })
    }
    pub(in crate::formal_bootstrap) fn housing_road_record(&self,key:&str,d:AdminId,day:i64)->bool{
        self.road_sites().get(key).is_some_and(|s|s.districts.contains(&d)
            && self.finance.roads.contracts.get(key).and_then(|v|v.first())
                .is_some_and(|w|w.finished(s) && w.shifts.last().is_some_and(|r|r.day<day)))
    }
    fn road_neighbor(&self,site:&Site,gov:&str,day:i64)->Option<String> {
        self.finance.roads.contracts.iter().find_map(|(k,rows)|{
            let other=self.road_sites().get(k)?;
            let first=rows.first()?;
            (first.finished(other) && first.shifts.last()?.day<day && self.road_owner(other)==Some(gov)
                && site.linkable(other) && self.road_operating(other) && first.clean(&self.ledger,k)).then(||k.clone())
        })
    }
    fn road_operating(&self,s:&Site)->bool {
        self.transport.network().availability(&format!("paid-road:{}",s.source)).is_some_and(|a|a.open && a.cause.is_none())
    }
    fn road_qualified(&self,gov:&str,grade:u8,day:i64)->bool {
        match grade {1=>true,2=>self.technology_known_by(gov,LINK,day),3=>self.technology_known_by(gov,PAVE,day),_=>false}
    }
    pub(in crate::formal_bootstrap) fn open_road_count(&self,gov:&str)->usize {
        let book=&self.finance.roads;
        self.open_bridges(gov)+book.contracts.iter().filter(|(k,v)|v.last().is_some_and(|w|w.owner==gov
            && self.road_sites().get(*k).is_some_and(|s|!w.finished(s) && self.road_owner(s)==Some(gov))
            && (!self.player_directs(gov) || book.orders.contains_key(*k)))).count()
    }

    fn road_bid(&self,site:&Site,gov:&str,at:usize,day:i64,available:u32)->Option<Bid> {
        let b=&self.finance.roads;
        let key=&site.source;
        if site.span_mm.is_some() {self.bridge_for_road(site,gov,day-1)?;}
        let grade=b.grade(site);
        if !self.road_qualified(gov,grade,day-1) || self.road_owner(site)!=Some(gov)
            || GOODS.into_iter().any(|g|self.org_registry.allocation.stopped(gov,g)
                || self.org_registry.allocation.stopped(&format!("paid-road:{key}"),g))
            || grade>1 && !self.road_operating(site) {return None;}
        let last=b.last(key);
        if last.is_none() && b.contracts.keys().any(|k|self.road_sites().get(k)
            .is_some_and(|other|other.ends.iter().all(|p|site.ends.contains(p)))) {return None;}
        if last.is_some_and(|w|w.shifts.last().is_none_or(|s|s.day>=day))
            || b.contracts.get(key).is_some_and(|rows|rows.iter().any(|w|!w.clean(&self.ledger,key))) {return None;}
        let active=last.filter(|w|!w.finished(site));
        if active.is_some_and(|w|w.owner!=gov || w.at!=at) || active.is_none() && self.allocation_room(gov)==0 {return None;}
        let tie=if grade==2 {
            let neighbor=if let Some(w)=active {w.tie.clone()?} else {self.road_neighbor(site,gov,day)?};
            let linked=self.road_sites().get(&neighbor)?;
            if self.road_owner(linked)!=Some(gov) || !self.road_operating(linked)
                || b.contracts[&neighbor].iter().any(|w|!w.clean(&self.ledger,&neighbor)) {return None;}
            Some(neighbor)
        } else {None};
        let district=site.districts[at];
        let unit=self.market_unit_at(&site.ends[at])?.to_owned();
        let center=self.administrative_market_book()?.districts.get(&district)?.0.clone();
        let local=self.macro_economy.local.get(&center)?;
        let market=self.macro_economy.markets().get(&unit)?.id.clone();
        if local.unit!=unit || active.is_some_and(|w|w.center!=center || w.unit!=unit || w.market!=market) {return None;}
        let rate=local.paid_sector_work(day*DAY)[1].0.filter(|n|(1..=1_000_000).contains(n))?;
        let prior=active.map_or(0,|w|w.hours);
        let remaining=required(site,grade)-prior;
        let inspect=remaining==8;
        let mut hours=(available/8*8).min(64).min(if inspect {8} else {remaining-8});
        let payer=format!("account:treasury:{gov}");
        let cash=self.discretionary_cash(gov).saturating_sub(i64::try_from(self.wages.unpaid_for(&payer)).unwrap_or(i64::MAX));
        let budget=if self.player_directs(gov) {cash} else {cash/28};
        while hours>=8 {
            let lots=quantities(grade,hours,inspect);
            let mut paid=[0;3];
            for ((g,n),cost) in lots.into_iter().zip(&mut paid) {
                *cost=self.macro_economy.construction_input_quote(&unit,&center,g,n).unwrap_or(0);
            }
            let total=paid.into_iter().try_fold(rate*i64::from(hours),i64::checked_add)?;
            if total<=budget.min(MAX_AMOUNT) && paid.iter().all(|&n|n>0) {
                let work=Work{owner:gov.into(),grade,at,center,unit,market,tie,shifts:Vec::new(),hours:prior};
                return Some(Bid{source:key.clone(),work,shift:Shift{day,hours,rate,paid,authorization:None,bound:true},total});
            }
            hours-=8;
        }
        None
    }
    pub(in crate::formal_bootstrap) fn viable_road_sites(&self,gov:&str)->Vec<(String,AdminId,u32,i64)> {
        let day=self.clock.current_day()+1;
        let mut out=Vec::new();
        if !self.public_works_authorized(gov,self.player_directs(gov).then_some(self.player.as_str())) {return out;}
        for site in self.road_sites().values() {
            for at in 0..2 {
                if let Some(q)=self.road_bid(site,gov,at,day,64).filter(|q|q.work.hours==0) {
                    out.push((q.work.center,site.districts[at],q.shift.hours,q.shift.rate));
                }
            }
        }
        out
    }
}
impl Site {
    fn linkable(&self,other:&Site)->bool {
        self.ends.iter().filter(|p|other.ends.contains(p)).count()==1
            && self.districts.iter().chain(&other.districts).any(|&d|d!=self.districts[0])
    }
}
