//! Strategic flight stations. The strip is a local administrative works
//! record. It does not add a map marker, a road or a public freight edge.
use super::*;
use crate::{formal_macro::LocalInputs,formal_ledger::{PaymentLeg,Ledger,MAX_AMOUNT},
    resource_geography::district_natural_traits,org_core::parliament::{Bill,is_veto}};
#[path="aviation/site.rs"]
mod site;
#[path="aviation/service.rs"]
mod service;
pub(in crate::formal_bootstrap) use service::AirBase;
#[path="aviation/orders.rs"]
mod orders;
#[path="aviation/ledger.rs"]
mod ledger;
#[path="aviation/history.rs"]
mod history;
#[path="aviation/flights.rs"]
mod flights;
#[path="aviation/civil.rs"]
mod civil;
#[path="aviation/foreign.rs"]
mod foreign;
#[path="aviation/water.rs"]
mod water;
pub(in crate::formal_bootstrap) use civil::MailBag;
use civil::Job;

const AIR:&str="powered_flight";
const SCHOOL:&str="military_aviation";
const TERM:i64=28;
const DAY:i64=MINUTES_PER_DAY;

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Hangars{
    #[serde(skip_serializing_if="water::Book::empty")]
    water:water::Book,
    #[serde(skip_serializing_if="foreign::Book::empty")]
    foreign:foreign::Book,
    fields:BTreeMap<String,Field>,
    signed:BTreeMap<String,Permit>,
    // Withdrawing a term suspends unattended shifts through its original end.
    #[serde(skip_serializing_if="BTreeMap::is_empty")]
    cancelled:BTreeMap<String,i64>,
    suppliers:BTreeMap<String,Permit>,
    #[serde(skip)]
    reserved:Vec<(Location,Task)>,
    #[serde(skip)]
    ground:BTreeMap<String,civil::Detail>,
}
impl Hangars{
    pub(super) fn empty(&self)->bool{self.fields.is_empty() && self.signed.is_empty() && self.cancelled.is_empty()
        && self.suppliers.is_empty() && self.foreign.empty() && self.water.empty()}
}

#[derive(Clone,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
struct Location{
    owner:String,works:String,center:String,market:String,d:AdminId,pool:String,
    strip:[[i32;2];2],petrol:bool,
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Permit{site:Location,signer:String,day:i64,through:u8,limit:i64,
    #[serde(default,skip_serializing_if="Option::is_none")]dest:Option<civil::Destination>}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Field{site:Location,log:Vec<Shift>}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Shift{
    #[serde(default,skip_serializing_if="Option::is_none")]civil:Option<civil::Detail>,
    day:i64,task:Task,rate:i64,costs:Vec<i64>,
    permit:Option<Permit>,supply:Option<Permit>,
    source:Option<String>,oil:Option<(String,String,i64)>,
    flight:Option<flights::Leg>,
}
#[derive(Clone,Copy,Serialize,Deserialize,Debug,Eq,PartialEq)]
#[serde(rename_all="snake_case")]
enum Task{
    Civil(Job),
    Survey,Clear,Workshop,Practice,Exam,Frame(u8),Trial(u8),
    Advanced,Instructor,Academy(u8),Duty,Training(u8),
}
use Task::*;
impl Task{
    fn ground(self)->[i64;4]{if let Civil(j)=self{j.ground()}else{[0;4]}}
    fn group(self)->u8{match self{
        Civil(j)=>j.group(),
        Survey|Clear|Workshop|Practice|Exam=>1,Frame(_)|Trial(_)=>2,
        Advanced|Instructor|Academy(_)=>3,Duty|Training(_)=>4,
    }}
    fn name(self)->&'static str{match self{
        Civil(j)=>j.name(),
        Survey=>"勘测",Clear=>"整地",Workshop=>"装设机身工坊",Practice=>"机修实训与地面操纵",
        Exam=>"发动机台试与滑行考核",Frame(_)=>"试飞机制造",Trial(_)=>"载人试飞",
        Advanced=>"航空机修进阶实训",Instructor=>"教员带飞考核",Academy(_)=>"军校建制",Duty=>"机务值勤",Training(_)=>"军校带飞",
    }}
    fn airborne(self)->bool{matches!(self,Trial(_)|Training(_)|Instructor)}
    // [laborers, qualified workers, specialists, hours per person].
    // Pilot seats are in addition to the operating crew on the PM bill.
    fn crew(self)->[i64;4]{match self{
        Civil(j)=>j.crew(),
        Survey=>[2,1,1,4],Clear=>[6,2,1,8],Workshop=>[2,3,1,8],
        Practice|Exam=>[1,3,1,8],Frame(n)=>[2,3,1,if n==13{4}else{8}],
        Trial(_)=>[1,2,1,2],Advanced=>[1,4,2,8],Instructor=>[1,3,2,4],
        Academy(_)=>[4,4,2,8],Duty=>[1,1,1,2],Training(_)=>[1,2,1,4],
    }}
    fn hours(self)->i64{let [a,b,c,h]=self.crew();(a+b+c)*h}
    fn fuel(self)->i64{match self{Civil(j)=>j.fuel(),Exam=>2,Trial(_)=>8,Instructor|Training(_)=>12,_=>0}}
    fn engine(self)->bool{matches!(self,Workshop|Frame(1)|Academy(1)|Civil(Job::Build(_,1)|Job::Tower(1)))}
    fn lots(self,w:&InitialWorld,petrol:bool)->Vec<(&'static str,i64)>{
        let bill=|id:&str,build:bool|{
            let e=w.technology_expansion(id).expect("registered aviation bills");
            let goods=if build{&e.commission.inputs}else{&e.operate.inputs};
            goods.iter().map(|p|(p.good.as_str(),i64::from(p.milli))).collect::<Vec<_>>()
        };
        let mut lots=match self{
            Civil(j)=>j.lots(w),
            Survey=>vec![("paper",2)],Clear=>vec![("lumber",120),("steel",5)],
            Workshop=>vec![("machinery",8),("lumber",60),("steel",8)],
            Practice|Advanced=>vec![("paper",2),("steel",1)],
            Exam=>vec![("paper",1),("steel",1)],
            Frame(1)=>bill(AIR,true),Academy(1)=>bill(SCHOOL,true),
            Trial(_)=>bill(AIR,false),Instructor|Training(_)=>bill(SCHOOL,false),
            Frame(_)|Academy(_)=>Vec::new(),Duty=>vec![("paper",1)],
        };
        if !petrol && self.fuel()>0{lots.push(("kerosene",self.fuel()));}
        lots
    }
}
impl Field {
    fn restart_requires_order(&self,day:i64,t:Task)->bool{
        if t==Practice{return self.log.iter().filter(|v|v.task==Practice).count()>=2;}
        if t!=Duty || self.log.last().is_some_and(|w|w.day+1==day){return false;}
        let mut prev=None;
        let mut starts=0;
        for w in self.log.iter().filter(|v|v.task.group()==4){
            if prev!=Some(w.day-1){starts+=1;}
            prev=Some(w.day);
        }
        starts>=2
    }
    fn next(&self,day:i64)->Option<Task>{
        let Some(last)=self.log.iter().rev().find(|w|w.task.group()<=4) else{return Some(Survey)};
        if last.day>=day{return None;}
        Some(match last.task{
            Civil(_)=>return None,
            Survey=>Clear,Clear=>Workshop,Workshop=>Practice,
            Practice if day-last.day>TERM=>Practice,Practice=>Exam,Exam=>Frame(1),
            Frame(n) if n<13=>Frame(n+1),Frame(_)=>Trial(1),
            Trial(1)=>Trial(2),Trial(_)=>Advanced,Advanced=>Instructor,Instructor=>Academy(1),
            Academy(n) if n<15=>Academy(n+1),Academy(_)=>Duty,
            Duty|Training(_)=>{
                let (days,n)=self.service();
                if days>=30 && n>=3{return None;}
                if day-last.day>1 || n>=3 || days<1+10*n {Duty}else{Training(n as u8+1)}
            }
        })
    }
    fn service(&self)->(u32,u32){
        let mut count=0;
        let mut tasks=0;
        let mut prev=None;
        for w in self.log.iter().rev().filter(|w|w.task.group()<=4){
            if w.task.group()!=4 || prev.is_some_and(|d|d!=w.day+1){break;}
            count+=1;
            tasks+=u32::from(matches!(w.task,Training(_)));
            prev=Some(w.day);
        }
        (count,tasks)
    }
}
