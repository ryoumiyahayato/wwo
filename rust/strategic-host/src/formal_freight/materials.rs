//! Separate, limited supplier releases. A delivery never mints a market good.
//! The issuing market collects the proceeds for producers at the actual origin.
use super::*;
use crate::{calendar::date_at_day,formal_ledger::{PaymentLeg,CURRENCY},formal_macro::LocalInputs,transport::TransportMode};
use crate::formal_bootstrap::{allocation::Claim,technology_v2::tariff_shift_present};
#[path="materials/orders.rs"]mod orders;
#[path="materials/delivery.rs"]mod delivery;
#[path="materials/history.rs"]mod history;
const DAY:i64=MINUTES_PER_DAY;
const LOAD:i64=2;
const ASSAY:i64=6;
const TERM:i64=28;
const KEY:&str="consumables";
const MAX_LOTS:u8=5;
const FEEDS:[Feed;3]=[Feed::Alumina,Feed::Cryolite,Feed::Electrode];

#[derive(Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
enum Feed{Alumina,Cryolite,Electrode}

impl Feed{
    fn id(self)->&'static str{match self{Self::Alumina=>"alumina",Self::Cryolite=>"cryolite",Self::Electrode=>"carbon_electrode"}}
    fn maker(self)->&'static str{match self{Self::Alumina=>"马赛 SFIA 氧化铝",Self::Cryolite=>"哥本哈根 Øresund 冰晶石",Self::Electrode=>"里昂 Vénissieux 碳电极"}}
    fn origin(self)->&'static str{match self{
        Self::Alumina=>"market:center:place:marseille",
        Self::Cryolite=>"market:center:hub:kingdom_of_denmark:copenhagen",
        Self::Electrode=>"market:center:place:lyon",
    }}
    fn unit(self)->&'static str{if self==Self::Cryolite{"kingdom_of_denmark"}else{"country_fra"}}
    // Game allotment worldwide, five lots per year, no carry. Marseille:
    // 1 t vs a reported 26 t/day in 1908. Copenhagen: 50 kg vs 7095 t
    // re-exported in 1912. Vénissieux: 350 kg vs 9000 t all grades
    // in 1917, 6600 t in 1940. Exclude the closure and wartime damage.
    fn issues(self,y:i64)->bool{match self{
        Self::Alumina=>y>=1908,Self::Cryolite=>y>=1912,
        Self::Electrode=>matches!(y,1917..=1929|1939..=1943),
    }}
    fn kg(self)->i64{match self{Self::Alumina=>200,Self::Cryolite=>10,Self::Electrode=>70}}
    // The Dalles appraisal: $28.75, $30 and $100 per short ton,
    // translated through an eight-hour $2.50 labor day, rounded up.
    fn price(self,rate:i64)->i64{
        let hours=match self{Self::Alumina=>92,Self::Cryolite=>96,Self::Electrode=>320};
        (rate*hours*self.kg()+906)/907
    }
}

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Book{
    #[serde(skip)] ready:Vec<Site>,
    bids:BTreeMap<String,Offer>,
    permits:BTreeMap<String,Permit>,
    shipments:BTreeMap<u64,Shipment>,
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Site{owner:String,firm:String,account:String,unit:String,center:String,to:String,shift:String,day:i64}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Quote{
    feed:Feed,serial:u8,from:String,rate:i64,fare:i64,dues:Vec<(String,i64)>,
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Offer{site:Site,rate:i64,lines:Vec<Quote>}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Permit{firm:String,center:String,day:i64,actor:String,limit:i64,feeds:Vec<Feed>}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Shipment{
    site:Site,line:Quote,rate:i64,permit:Option<Permit>,arrival:Option<Landing>,inspection:Option<Inspection>,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Landing{place:String,minute:i64,refund:i64,interrupted:bool}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Inspection{day:i64,grams:i64}

fn customs(t:u64)->String{format!("special-lot:{t}")}
fn hold(t:u64)->String{format!("special-receive:{t}")}
fn batch(t:u64)->String{format!("special-sale:{t}")}
fn bundle(s:&Site)->String{format!("material-order:{}:{}",s.firm,s.day)}

impl Site{
    fn receipts(&self,q:&Quote,t:u64,rate:i64,seller:String,worker:String)
        ->[(String,String,i64,&'static str,String);3]{
        [(batch(t),seller,q.feed.price(q.rate),"goods",q.reference(self,rate)),
            (format!("special-load:{t}"),worker,LOAD*q.rate,"wage",batch(t)),
            (format!("transport:fare:{t}"),TRANSPORT_ACCOUNT.into(),q.fare,"transport_fare",format!("transport:{t}"))]
    }
}

impl Quote{
    fn duty(&self)->i64{self.dues.iter().map(|r|r.1).sum()}
    fn invoice(&self,rate:i64)->i64{
        self.feed.price(self.rate)+self.rate*LOAD+self.fare+self.duty()+rate*(LOAD+ASSAY)
    }
    fn reference(&self,s:&Site,rate:i64)->String{
        format!("{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{:?}",self.feed.id(),self.feed.kg(),
            date_at_day(s.day).0,self.serial,s.owner,s.firm,s.center,s.shift,self.from,s.to,self.rate,rate,self.fare,self.dues)
    }
}
impl Offer{
    fn gross(&self)->i64{self.lines.iter().map(|q|q.invoice(self.rate)).sum()}
    fn feeds(&self)->Vec<Feed>{self.lines.iter().map(|q|q.feed).collect()}
}
impl Book{
    pub(super) fn empty(&self)->bool{self.bids.is_empty() && self.permits.is_empty() && self.shipments.is_empty()}
    pub(super) fn moving(&self)->impl Iterator<Item=u64>+'_{
        self.shipments.iter().filter_map(|(&t,l)|l.arrival.is_none().then_some(t))
    }
    fn serial(&self,feed:Feed,year:i64)->Option<u8>{
        if !feed.issues(year){return None;}
        let issued=self.shipments.values().filter(|l|l.line.feed==feed && date_at_day(l.site.day).0==year).count();
        (issued<usize::from(MAX_LOTS)).then(||issued as u8+1)
    }
    fn missing(&self,firm:&str,center:&str,feed:Feed)->bool{
        !self.shipments.values().any(|l|l.site.firm==firm && l.site.center==center && l.line.feed==feed
            && l.arrival.as_ref().is_none_or(|a|!a.interrupted) && l.inspection.as_ref().is_none_or(|a|a.grams>0))
    }
}
