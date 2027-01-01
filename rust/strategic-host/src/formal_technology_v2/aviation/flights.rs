use super::*;
use crate::l0_seasons::{wet_road_month,crop_day,Shock};

#[derive(Clone,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Leg{
    depart:i64,turn:i64,returned:i64,track:[[i32;2];3],pilot:String,passes:u8,
}
impl Location {
    pub(super) fn flyable(&self,day:i64)->bool{
        self.strip.iter().all(|p|{
            let pt=site::point(*p);
            !wet_road_month(pt,day-1) && crop_day(day-1,pt).shock!=Shock::Flood
        })
    }
    // Strategic local circuits. 500 m per pass, 60 km/h in flight;
    // taxi, inspection and turnaround are inside the paid shift.
    pub(super) fn sortie(&self,day:i64,t:Task)->Option<Leg>{
        let passes=match t{
            Trial(1)=>10,Trial(2)=>20,Instructor=>30,Training(n)=>10*n,_=>return None,
        };
        let [a,b]=self.strip;
        let depart=(day-1)*DAY+600;
        Some(Leg{depart,turn:depart+1,returned:depart+i64::from(passes),track:[a,b,a],
            pilot:self.pool.clone(),passes})
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn flight_facts(&self,minute:i64)->Vec<MilestoneObservation>{
        let mut out=Vec::new();
        for f in self.technology_v2.air.fields.values(){
            let Some(w)=f.log.last().filter(|w|w.day*DAY==minute) else{continue};
            if !matches!(w.task,Trial(_)|Duty|Training(_)) || !f.clear(&self.ledger){continue;}
            let [longitude_e6,latitude_e6]=f.site.strip[0];
            let origin=Origin{site_id:format!("airfield:{}",f.site.works),longitude_e6,latitude_e6};
            let fact=if matches!(w.task,Trial(_)){
                let n=f.log.iter().filter(|v|matches!(v.task,Trial(_)) && v.flight.as_ref()
                    .is_some_and(|l|l.returned<=minute)).count() as u32;
                ObservedFact::PoweredFlight{piloted_powered_flights_returned:n,distinct_flight_days:n}
            }else{
                let (days,n)=f.service();
                ObservedFact::OperationalMilitaryAviation{standing_air_unit_service_days:days,completed_air_service_assignments:n}
            };
            out.push(MilestoneObservation{origin,subject_id:f.site.owner.clone(),fact});
        }
        out
    }

    pub(in crate::formal_bootstrap) fn flight_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        self.postal_agreement_adoption(owner,out);
        self.control_adoption(owner,out);
        self.boat_adoption(owner,out);
        let a=&self.technology_v2.air;
        if let Some(p)=a.signed.get(owner).filter(|p|p.through>1){
            let id=match p.through{2=>AIR,3|4=>SCHOOL,8=>civil::NAV,9=>civil::CONTROL,_=>civil::MAIL};
            out.signed(id,p.day,&p.site.center,"飞行场分期令");
        }
        for f in a.fields.values().filter(|f|f.site.owner==owner && f.clear(&self.ledger)){
            for w in &f.log{
                let name=&f.site.center;
                match w.task{
                    Frame(13)=>out.installed(AIR,w.day,name,"试飞机一架"),
                    Academy(15)=>out.installed(SCHOOL,w.day,name,"飞行训练队一处"),
                    Trial(_)=>out.used(AIR,w.day,name,1,"架次返场"),
                    Training(_)=>out.used(SCHOOL,w.day,name,1,"人次带飞返场"),
                    Civil(Job::Build(n,18))=>out.installed(civil::MAIL,w.day,name,format!("第{n}架邮机")),
                    Civil(Job::File)=>out.installed(civil::NAV,w.day,name,"航线实勘备案"),
                    Civil(Job::Tower(10))=>out.installed(civil::CONTROL,w.day,name,"塔台完工"),
                    Civil(Job::Run(n,km))=>if let Some(v)=&w.civil{
                        let leg=format!("{name} → {}",v.dest.place);
                        out.used(civil::MAIL,w.day,&leg,v.bags.len() as i64,"袋交付");
                        if km>90{out.used(civil::NAV,w.day,&leg,i64::from(km)*2,"公里往返");}
                        if n>1{out.used(civil::CONTROL,w.day,name,2*i64::from(n),"次起降");}
                    },
                    _=>{}
                }
            }
        }
    }
}
