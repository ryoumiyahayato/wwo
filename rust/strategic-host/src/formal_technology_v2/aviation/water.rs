// Civil water aerodromes only use verified station approaches. They do not create
// transport edges. A licence, aircraft and every sale belong to one works.
use super::*;
use crate::transport::map_data::distance_km;
use crate::formal_ledger::TRANSPORT_ACCOUNT;
use site::point;
#[path="water/shore.rs"]mod shore;
#[path="water/work.rs"]mod work;
#[path="water/passenger.rs"]mod passenger;
#[path="water/history.rs"]mod history;
#[path="water/transfer.rs"]mod transfer;
use transfer::{Feeder,Haul};
const BOAT:&str="flying_boat_service";
#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Book{
    lines:BTreeMap<String,Line>,
    #[serde(skip)]held:Vec<(String,JobDay)>,
}
impl Book{
    pub(super) fn empty(&self)->bool{self.lines.is_empty()}
    pub(super) fn crews(&self)->impl Iterator<Item=(&String,[i64;4])>{
        self.held.iter().flat_map(|(key,t)| self.lines[key].crews(*t))
    }
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Pier{
    station:String,d:AdminId,center:String,pool:String,market:String,
    shore:[i32;2],lane:[[i32;2];2],walk:i64,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Route{owner:String,works:String,from:Pier,to:Pier,km:u16}
impl Route{
    fn depart(&self)->i64{540+self.from.walk+15}
    fn land(&self)->i64{self.depart()+i64::from(self.km)}
    fn arrive(&self)->i64{self.land()+self.to.walk+15}
    fn batch(&self,day:i64)->String{format!("float:{}:{day}",self.works)}
    fn reference(&self,t:JobDay)->String{format!("{self:?}/{t:?}")}
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Licence{signer:String,day:i64,limit:i64}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Line{
    #[serde(default,skip_serializing_if="Option::is_none")]feeder:Option<Feeder>,
    route:Route,request:Option<(String,i64)>,permit:Option<Licence>,release:Option<Licence>,
    log:Vec<Work>,tickets:Vec<Ticket>,
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Work{
    #[serde(default,skip_serializing_if="Option::is_none")]rail:Option<Haul>,
    task:JobDay,day:i64,rates:[i64;2],costs:Vec<i64>,source:Option<String>,
    permit:Option<Licence>,release:Option<Licence>,stage:Option<Stage>,
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
enum JobDay{SurveyBoth,PierWest,PierEast,Conversion,Check,BuildHull(u8),Test,Overhaul,Passenger,Send,Unload,Fit}
use JobDay::*;
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
enum Stage{Ready,Boarding,Out,Landing,Divert,Return,Closed,Aborted,Returned}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Ticket{person:String,payer:String,day:i64,sold:i64,fare:i64,paid_out:Option<i64>,refund:Option<i64>}
impl Ticket{
    fn active(&self)->bool{self.refund.is_none() && self.paid_out.is_none()}
}
impl Line{
    fn next(&self)->JobDay{
        match self.log.last().map(|w|w.task){
            None=>SurveyBoth,Some(SurveyBoth)=>PierWest,Some(PierWest)=>PierEast,Some(PierEast)=>Conversion,
            Some(Conversion)=>Check,Some(Check)=>if self.feeder.is_some(){Send}else{BuildHull(1)},
            Some(Send)=>Unload,Some(Unload)=>Fit,Some(Fit)=>BuildHull(2),
            Some(BuildHull(k)) if k<19=>BuildHull(k+1),Some(BuildHull(_))=>Test,
            Some(Test) if self.log.last().unwrap().stage!=Some(Stage::Closed)=>Test,
            _=>if self.log.iter().rev().take_while(|v|v.task!=Overhaul)
                .filter(|v|matches!(v.stage,Some(Stage::Closed|Stage::Returned))).take(3).count()==3{Overhaul}else{Passenger},
        }
    }
    fn open(&self,day:i64)->bool{
        self.log.last().is_none_or(|w|w.day<day && matches!(w.stage,None|Some(Stage::Closed|Stage::Aborted|Stage::Returned)))
    }
    fn clear(&self,l:&Ledger)->bool{
        self.log.iter().all(|w|w.ids(&self.route).into_iter().all(|id|!l.disputed(&id)))
    }
}
fn hours([a,b,c,h]:[i64;4])->i64{(a+b+c)*h}
impl JobDay{
    fn engine(self)->bool{matches!(self,Send|BuildHull(1))}
    fn flight(self)->bool{matches!(self,Test|Passenger)}
    fn crew(self)->[i64;4]{match self{
        SurveyBoth=>[1,1,1,4],PierWest=>[3,2,1,8],PierEast=>[0;4],
        Conversion|Check=>[1,3,2,8],BuildHull(k)=>[4,4,1,if k==19{6}else{8}],
        Test|Passenger=>[1,2,1,8],Overhaul=>[1,2,1,6],Send|Unload=>[1,1,0,2],Fit=>[4,4,1,8],
    }}
    fn ground(self)->[i64;4]{match self{
        SurveyBoth=>[1,1,1,4],PierEast=>[3,2,1,8],Test|Passenger=>[1,1,1,4],_=>[0;4],
    }}
    fn lots(self,w:&InitialWorld,km:u16)->Vec<(&'static str,i64)>{
        let bill=|build:bool|{
            let e=w.technology_expansion(BOAT).expect("water aviation bill");
            let goods=if build{&e.commission.inputs}else{&e.operate.inputs};
            goods.iter().map(|p|(p.good.as_str(),i64::from(p.milli))).collect::<Vec<_>>()
        };
        match self{
            SurveyBoth=>vec![("paper",2)],PierWest|PierEast=>vec![("lumber",240),("steel",15)],
            Send=>bill(true).into_iter().filter(|(g,_)|*g=="machinery").collect(),
            Unload=>vec![],Fit=>bill(true).into_iter().filter(|(g,_)|*g!="machinery").collect(),
            Conversion=>vec![("cotton_cloth",2),("lumber",5),("steel",2)],
            Check=>vec![("kerosene",2),("paper",1)],BuildHull(1)=>bill(true),BuildHull(_)=>vec![],
            Overhaul=>vec![("steel",4),("cotton_cloth",3),("lumber",10)],
            Test|Passenger=>{
                let mut lots=bill(false);
                for p in &mut lots{p.1*=2;}
                lots.push(("kerosene",4+(i64::from(km)*2+4)/5));lots
            }
        }
    }
}
