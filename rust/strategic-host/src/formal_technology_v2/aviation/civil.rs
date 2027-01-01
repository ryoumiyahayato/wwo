use super::*;
use crate::transport::map_data::distance_km;
use crate::resource_geography::agriculture::CellId;
#[path="civil/route.rs"]
mod route;
#[path="civil/records.rs"]
pub(super) mod records;

pub(super) const MAIL:&str="scheduled_airmail";
pub(super) const NAV:&str="civil_air_navigation";
pub(super) const CONTROL:&str="aerodrome_control";

#[derive(Clone,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct MailBag{
    pub publication:u64,pub issue:i64,pub offset:i64,pub price:i64,
    pub reader_org:String,pub reader:String,pub address:String,pub signer:String,
    pub payer:String,pub publisher:String,pub fee:i64,
}
impl MailBag{
    pub(in crate::formal_bootstrap) fn print_receipt(&self)->String{format!("purchase:character-press:{}:{}",self.publication,self.issue)}
    pub(super) fn reference(&self)->String{
        format!("post:{}:{}:{}:{}:{}:{}:{}",self.publication,self.issue,self.offset,self.reader_org,self.reader,self.address,self.signer)
    }
}
#[derive(Clone,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Destination{
    pub place:String,pub ground:Location,pub km:u16,
}

#[derive(Clone,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Detail{
    pub dest:Destination,pub rate:i64,pub bags:Vec<MailBag>,
    pub leave:i64,pub land:i64,pub back:i64,
}
#[derive(Clone,Copy,Serialize,Deserialize,Debug,PartialEq,Eq)]
#[serde(rename_all="snake_case")]
pub(super) enum Job{
    Select,Grade,Dispatch,Certify,Build(u8,u8),Run(u8,u16),Plot(u8),Check(u16),File,
    Tower(u8),
}
use Job::*;

impl Job{
    pub(super) fn name(self)->&'static str{match self{
        Select=>"勘测落地带",Grade=>"整修落地带",Dispatch=>"航邮机修和调度实训",Certify=>"考核航邮机修与调度",
        Build(1,_)=>"邮机首架制造",Build(_,_)=>"邮机增造",Run(1,_)=>"单机周班",Run(_,_)=>"双机塔台周班",
        Plot(_)=>"航图室组建",Check(_)=>"航线勘飞",File=>"航标与航图备案",Tower(_)=>"塔台安装与调度实训",
    }}
    pub(super) fn group(self)->u8{match self{
        Select|Grade|Dispatch|Certify=>5,Build(1,_)=>6,Run(..)=>7,Plot(_)|Check(_)|File=>8,Build(..)|Tower(_)=>9,
    }}
    pub(super) fn crew(self)->[i64;4]{match self{
        Select=>[1,1,1,4],Grade=>[1,1,1,8],Dispatch|Certify=>[1,4,2,8],
        Build(_,n)=>[3,3,1,if n==18{4}else{8}],
        Plot(_)=>[1,1,1,8],Check(_)=>[1,2,1,4],File=>[0,1,1,8],Tower(_)=>[6,3,1,8],
        // Two four-hour movements per crew, including turnaround and
        // inspection. Twin service adds an independent eight-hour tower.
        Run(1,_)=>[1,2,1,8],Run(_,_)=>[2,5,3,8],
    }}
    pub(super) fn ground(self)->[i64;4]{match self{
        Select=>[2,1,1,4],Grade=>[6,2,1,8],Run(n,_)=>[i64::from(n),i64::from(n),0,4],
        Check(_)=>[1,1,0,4],_=>[0;4],
    }}
    pub(super) fn flights(self)->u8{match self{Run(n,_)=>n,Check(_)=>1,_=>0}}
    pub(super) fn fuel(self)->i64{match self{
        Run(_,km)|Check(km)=>i64::from(self.flights())*(4+(i64::from(km)*2+4)/5),Certify=>2,_=>0,
    }}
    pub(super) fn lots(self,w:&InitialWorld)->Vec<(&'static str,i64)>{
        let bill=|id:&str,build:bool|{
            let e=w.technology_expansion(id).expect("registered civil aircraft");
            let inputs=if build{&e.commission.inputs}else{&e.operate.inputs};
            inputs.iter().map(|v|(v.good.as_str(),i64::from(v.milli))).collect::<Vec<_>>()
        };
        match self{
            Select=>vec![("paper",2)],Grade=>vec![("lumber",120),("steel",5)],
            Dispatch|Certify=>vec![("paper",2),("steel",1)],
            Build(_,1)=>bill(MAIL,true),Plot(1)=>bill(NAV,true),Tower(1)=>bill(CONTROL,true),
            Check(_)=>bill(AIR,false),File=>bill(NAV,false),
            Run(n,_)=>{
                let mut lots=bill(MAIL,false);
                for p in &mut lots{p.1*=2*i64::from(n);}
                if n>1{for (g,q) in bill(CONTROL,false){
                    if let Some(p)=lots.iter_mut().find(|p|p.0==g){p.1+=q;}else{lots.push((g,q));}
                }}
                lots
            }
            _=>Vec::new(),
        }
    }
}
impl Detail{
    pub(super) fn wage(&self,t:Task)->i64{
        let [a,b,c,h]=t.ground();(a+b+c)*h*self.rate
    }
    pub(super) fn reference(&self,t:Task)->String{
        let g=&self.dest.ground;
        format!("{}:{:?}:{}:{}:{}:{}:{}:{}:{}:{}:{}",self.dest.place,t,g.d.index(),g.pool,g.center,g.strip[0][0],g.strip[0][1],
            g.strip[1][0],g.strip[1][1],self.dest.km,self.rate)
    }
}
