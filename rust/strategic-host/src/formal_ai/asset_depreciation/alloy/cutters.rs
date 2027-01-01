//! A machine-tool pack is 1 milli of machinery (3.5 kg). The original
//! alloy service remains complete. Only a separate dressing job can
//! consume a pack and restore one further increment of lost capacity.
use super::*;
use crate::{administrative::AdminId,formal_ledger::TRANSPORT_ACCOUNT,
    transport::{ModeSet,TransportMode,operations::{Plan,Traffic}}};
#[path="cutters/haul.rs"]
mod haul;
#[path="cutters/history.rs"]
mod history;
#[path="cutters/orders.rs"]
mod orders;
#[path="cutters/contact.rs"]
mod contact;

const TECH:&str="carbide_cutting_tools";
const METHODS:[&str;3]=["machine_works.inspected","machine_works.ground","machine_works.individual_drives"];

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Cutters {
    signed:BTreeMap<String,Order>,
    stock:BTreeMap<String,Pack>,
    closed:BTreeMap<String,Pack>,
    samples:BTreeMap<String,Vec<contact::Contact>>,
    #[serde(skip)]
    today:BTreeMap<(String,AdminId),contact::Issue>,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Order{owner:String,peer:String,hard:bool,day:i64,cap:i64}

#[derive(Serialize,Deserialize,Clone)]
#[serde(deny_unknown_fields)]
struct Pack {
    maker:String,buyer:String,gov:String,source:String,dest:String,origin:String,center:String,
    day:i64,output:String,hard:bool,tool:i64,power:i64,rate:i64,
    load:Option<Cart>,runs:Vec<Run>,unload:Option<Cart>,job:Option<Job>,
}
#[derive(Serialize,Deserialize,Clone)]
#[serde(deny_unknown_fields)]
struct Cart {day:i64,days:i64,fee:i64,hours:i64,rate:i64}
#[derive(Serialize,Deserialize,Clone)]
#[serde(deny_unknown_fields)]
struct Run{ticket:u64,day:i64,from:String,fare:i64,carrier:Option<String>,landed:Option<(String,i64,i64)>}
#[derive(Serialize,Deserialize,Clone)]
#[serde(deny_unknown_fields)]
struct Job{part:Bid,day:i64,before:i64,rate:i64,power:i64}

impl Cutters {
    pub(super) fn empty(&self)->bool{
        self.signed.is_empty() && self.stock.is_empty() && self.closed.is_empty() && self.samples.is_empty()
    }
}
impl Pack {
    fn id(&self)->String{format!("cutters:{}:{}:{}",self.maker,self.buyer,self.day)}
    fn prep(&self)->i64{if self.hard{3}else{2}}
    fn kwh(&self)->i64{if self.hard{12}else{6}}
    fn hours(&self)->i64{if self.hard{5}else{8}}
    fn cost(&self)->Option<i64>{
        self.tool.checked_add(self.power)?.checked_add(self.rate.checked_mul(self.prep()+1)?)
            .filter(|n|(1..=MAX_AMOUNT).contains(n))
    }
    fn bills(&self,worker:&str,maker:&str,market:&str)->Vec<(String,String,i64,&'static str,String)>{
        let k=self.id();
        vec![(format!("{k}:power"),market.into(),self.power,"goods","electricity_service".into()),
            (format!("{k}:tool"),market.into(),self.tool,"goods","machinery".into()),
            (format!("{k}:pay"),worker.into(),self.rate*self.prep(),"wage",self.origin.clone()),
            (format!("{k}:fee"),maker.into(),self.rate,"goods",
                format!("{}:{}:{}:{}:{}",self.gov,self.source,self.dest,self.center,u8::from(self.hard)))]
    }
}
impl InitialWorld {
    fn clear_part(&self,b:&Bid)->bool{
        self.valid_alloy_bid(b,true) && !self.ledger.disputed(&b.output) && !self.ledger.disputed(&b.shift)
            && !self.ledger.disputed(&b.batch()) && b.invoices("","","").iter().all(|x|!self.ledger.disputed(&x.0))
    }

    fn finish_cut(&mut self,l:&mut Pack,day:i64,input:&mut LocalInputs)->io::Result<()>{
        let Some(w)=l.unload.as_ref() else{return Ok(())};
        if day<w.day+w.days || l.job.is_some() || l.receipts().iter().any(|id|self.ledger.disputed(id)){return Ok(());}
        let Some(p)=self.funded_site_base(&l.buyer) else{return Ok(())};
        let Some(wear)=self.enterprises.industry_wear.get(&l.buyer) else{return Ok(())};
        let Some(b)=self.technology_v2.alloy.delivered.get(&l.buyer) else{return Ok(())};
        if wear.overdue_lines!=0 || wear.loss_bp<=0 || day<=i64::from(b.day) || b.center!=l.center
            || self.cut_before(b) || !self.clear_part(b) || !self.cut_customer(l)
            || !self.macro_economy.yard_trial_hours(&l.center,input,p.district_id,l.hours()){return Ok(());}
        let minute=day*MINUTES_PER_DAY;
        let Some(node)=self.macro_economy.local.get(&l.center) else{return Ok(())};
        let Some(rate)=node.paid_sector_work(minute)[1].0.filter(|n|(1..=MAX_AMOUNT/32).contains(n)) else{return Ok(())};
        let wage=rate*l.hours();
        let unit=p.polity.clone();
        let d=p.district_id;
        let Ok(power)=self.macro_economy.construction_input_quote(&unit,&l.center,"electricity_service",10) else{return Ok(())};
        let Ok(worker)=self.ledger.opening_class_account(&l.center,0) else{return Ok(())};
        let key=format!("{}:dress:{}",l.id(),b.batch());
        let pay=format!("{key}:hours");
        let energy=format!("{key}:power");
        let payer=p.account();
        let market=self.macro_economy.markets()[&unit].id.clone();
        let seller=Ledger::market_account_id(&market);
        if power<=0 || power>self.cut_room(l,day)-wage || self.ledger.has_payment_batch(&key)
            || self.ledger.retired_order(&key) || self.ledger.room_for_receipt(&worker).unwrap_or(0)<wage
            || node.receipts_due>MAX_AMOUNT-power || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<power{return Ok(());}
        let legs=[PaymentLeg{id:&pay,from:&payer,to:&worker,amount:wage,kind:"wage",reference:&key},
            PaymentLeg{id:&energy,from:&payer,to:&seller,amount:power,kind:"goods",reference:"electricity_service"}];
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&unit,&l.center,&[("electricity_service",10)],|prices|{
            if prices[0]!=power{return Err(invalid("返修电价变化"));}
            ledger.with_market_seller(&market,|q|q.batch_payment(&key,&legs,minute,&BTreeMap::new()))
        })?;
        *input.resources.district_budget(d).unwrap()-=l.hours() as f64;
        input.hours-=l.hours() as f64;
        l.job=Some(Job{part:b.clone(),day,before:wear.loss_bp,rate,power});
        self.enterprises.industry_wear.get_mut(&l.buyer).unwrap().recover();
        self.technology_v2.alloy.cutters.signed.remove(&l.buyer);
        Ok(())
    }
    fn cut_before(&self,b:&Bid)->bool{
        self.technology_v2.alloy.cutters.closed.values().any(|l|l.buyer==b.buyer
            && l.job.as_ref().is_some_and(|j|j.part.day==b.day))
    }
}
