// The school identifies the delivered airframe and pilot course. The
// payroll, oil, labour and stores for a deck shift belong to the port.
use super::*;
use crate::administrative::AdminId;
pub(super) const TRAIN:&str="carrier_aircrew_training";

#[derive(Clone,Copy,Debug,PartialEq,Serialize,Deserialize)]
pub(super) enum Work{Test(u8),Fix,Check,Watch{fit:bool,load:bool}}
impl Work{
    pub(super) fn flight(self)->bool{matches!(self,Self::Test(_))}
    pub(super) fn crew(self)->[i64;4]{match self{
        Self::Watch{..}=>[3,4,2,8],
        Self::Test(_)=>[3,3,2,6],Self::Fix=>[2,3,1,8],Self::Check=>[1,2,1,6],
    }}
    pub(super) fn lots(self)->Vec<(&'static str,i64)>{match self{
        Self::Watch{..}=>self.cover_lots(),
        Self::Test(_)=>vec![("paper",2),("cotton_cloth",1)],
        Self::Fix=>fighter::repair_lots(),
        Self::Check=>vec![("steel",5),("lumber",5),("copper",1)],
    }}
    pub(super) fn label(self)->String{match self{
        Self::Watch{..}=>"远海空中掩护".into(),
        Self::Test(k)=>format!("舰上第{k}/3次考核（游戏标准）· 原机组及教员 · 09:00 三圈30分钟 · 实收无损才合格"),
        Self::Fix=>"本舰驻港修复受损飞机".into(),Self::Check=>"本舰驻港三架次检修".into(),
    }}
}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Duty{
    pub(super) work:Work,pub(super) edge:String,circuit:[Point;2],
    center:String,pool:String,market:String,d:AdminId,
}
impl Duty{
    pub(super) fn position(&self,t:i64)->Point{
        let t=t.rem_euclid(10);
        along(self.circuit[0],self.circuit[1],t.min(10-t),5)
    }
    fn site(w:&InitialWorld,home:&str)->Option<(AdminId,String,String)>{
        let p=catalogue().ok()?.ports.get(home)?;
        let g=&w.administrative_opening;
        let d=g.station_district(w.transport.network(),&p.transport_node_id).or_else(||g.district_at(p.lon_lat?))?;
        let unit=w.market_unit_at(&p.transport_node_id).unwrap_or(&p.market_unit);
        let market=w.macro_economy.markets().get(unit)?.id.clone();
        Some((d,w.stock_center(unit,&p.transport_node_id),market))
    }
    pub(super) fn valid(&self,w:&InitialWorld,home:&str,day:i64)->bool{
        let Some((d,center,market))=Self::site(w,home) else{return false;};
        let Some(b)=w.administrative_market_book() else{return false;};
        d==self.d && center==self.center && market==self.market
            && b.fixed_residence_district(&self.pool)==Some(d) && b.pool_markets.get(&self.pool)==Some(&center)
            && w.deck_circuit(home,&self.edge)==Some(self.circuit)
            && (!self.work.flight() || self.circuit.iter().all(|&p|sortie::dry(p,day)
                && [540,555,570].into_iter().all(|t|w.water_surface(p,day*DAY+t)<=2)))
    }
    pub(super) fn live(&self,w:&InitialWorld,o:&str)->bool{
        w.deck_access(o,&self.edge) && w.supply_controller(self.d)==Some(o)
            && w.jurisdiction_controller(self.d)==Some(o) && w.administration().get(self.d).is_some_and(|d|!d.contested)
    }
}
impl History{
    pub(super) fn duty(&self)->Option<Work>{
        if self.damage{Some(Work::Fix)}else if self.wear>=3{Some(Work::Check)}
        else if self.tests<3{Some(Work::Test(self.tests+1))}else{None}
    }
}
impl Job{
    pub(in crate::formal_bootstrap::army::aviation) fn crew_pool(&self)->&String{
        self.aboard_duty().map_or(&self.base.pool,|d|&d.pool)
    }
    fn aboard_duty(&self)->Option<&Duty>{
        match &self.deck()?.task{OnDeck(d)|Cover(d,_)=>Some(d),_=>None}
    }
    pub(in crate::formal_bootstrap::army::aviation) fn workplace(&self)->std::borrow::Cow<'_,AirBase>{
        let Some(d)=self.aboard_duty() else{return std::borrow::Cow::Borrowed(&self.base);};
        std::borrow::Cow::Owned(AirBase{center:d.center.clone(),market:d.market.clone(),pool:d.pool.clone(),d:d.d,..self.base.clone()})
    }
    pub(in crate::formal_bootstrap::army::aviation) fn field_open(&self,w:&InitialWorld)->bool{
        if let Some(d)=self.aboard_duty(){
            return d.live(w,&self.owner) && self.deck().is_some_and(|p|w.carrier_at_home(&p.ship,&self.owner));
        }
        w.air_dry(&self.base,self.day)
    }
}
impl Entry{
    pub(super) fn on_deck_until(&self)->Option<i64>{
        let d=self.job.aboard_duty()?;
        Some(self.job.day*DAY+480+d.work.crew()[3]*60)
    }
    pub(in crate::formal_bootstrap::army::aviation) fn deck_recall(&self)->Option<i64>{
        if let Some((_,s))=self.job.group(){return Some(s.launch(self.job.day)+15);}
        if self.job.aboard_duty().is_some_and(|d|d.work.flight()){Some(self.job.day*DAY+555)}else{self.transfer_time()}
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn deck_training_record(&self,o:&str,day:i64)->bool{
        self.armies.air.logs.values().flatten().any(|r|r.job.owner==o && r.loaded && r.job.day<day && r.transfer_time().is_some())
    }
    pub(in crate::formal_bootstrap) fn deck_training_site(&self,o:&str)->bool{
        let day=self.clock.current_day();
        crate::calendar::date_at_day(day).0>=1926 && self.deck_training_record(o,day)
            && !self.training_jobs(o,day+1,true).is_empty()
    }
    pub(super) fn training_jobs(&self,o:&str,day:i64,study:bool)->Vec<Job>{
        let mut out=Vec::new();
        let Some(book)=self.administrative_market_book() else{return out;};
        for b in self.military_airfields(o,day){
            let Some(log)=self.armies.air.logs.get(&b.trainer) else{continue;};
            if !log.iter().all(|e|e.clear(self)){continue;}
            for e in log.iter().filter(|e|e.loaded && e.job.owner==o && e.job.day<day){
                let Some(p)=e.job.deck() else{continue;};
                let Transfer(f)=&p.task else{continue;};
                if !self.carrier_at_home(&p.ship,o) || !self.deck_access(o,&f.edge){continue;}
                let s=History::prior(log,&p.ship,p.slot);
                let work=if s.ready_to_sail(){
                    if !study && !self.technology_known_by(o,GROUP,day-1){continue;}
                    s.watch()
                }else{let Some(work)=s.duty() else{continue;};work};
                let Some(port)=self.carrier_home(&p.ship,o,day) else{continue;};
                let Some((d,center,market))=Duty::site(self,port) else{continue;};
                let Some(circuit)=self.deck_circuit(port,&f.edge) else{continue;};
                let Some((pool,_))=book.pool_markets.iter().find(|(pool,c)|**c==center
                    && book.fixed_residence_district(pool)==Some(d) && book.portions(pool,&center,1).len()==1
                    && !self.yard_shifts().chain(self.phone_shifts()).chain(self.flight_shifts()).chain(self.flight_labor())
                        .chain(self.radio_shifts()).any(|k|k==*pool)
                    && self.air_headcount(pool,day,work.crew())
                    && (!study || self.air_headcount(pool,day,Work::Test(1).crew()))) else{continue;};
                let make=|work|{
                    let duty=Duty{work,edge:f.edge.clone(),circuit,center:center.clone(),market:market.clone(),pool:pool.clone(),d};
                    Job{owner:o.into(),day,base:b.clone(),mission:Mission::Deck(Deck{task:OnDeck(duty),..p.clone()})}
                };
                let viable=|j:&Job|j.deck().is_some_and(|a|a.ready(self,j) && a.live(self,o)) && self.air_watch_quote(j.clone()).is_some();
                let j=make(work);
                if matches!(work,Work::Watch{..}){
                    let Some(duty)=j.aboard_duty().filter(|d|d.live(self,o)) else{continue;};
                    for screen in self.screen_options(&p.ship,o,day,study){
                        let mut patrol=j.clone();
                        patrol.mission=Mission::Deck(Deck{task:Cover(duty.clone(),screen),..p.clone()});
                        if patrol.deck().is_some_and(|m|m.ready(self,&patrol)) && self.air_watch_quote(patrol.clone()).is_some(){
                            out.push(patrol);
                        }
                    }
                    continue;
                }
                if viable(&j) && (!study || work.flight() || viable(&make(Work::Test(1)))){out.push(j);}
            }
        }
        out
    }
    pub(super) fn training_adoption(&self,o:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(TRAIN){return;}
        if let Some(r)=self.armies.air.orders.get(o).filter(|r|r.job.aboard_duty().is_some() && r.job.group().is_none()){
            out.signed(TRAIN,r.job.day-1,r.job.workplace().center.clone(),r.job.label());
        }
        for log in self.armies.air.logs.values(){
            for e in log.iter().filter(|e|e.job.owner==o){
                if !e.clear(self){break;}
                let Some(p)=e.job.deck() else{continue;};
                let Some(d)=e.job.aboard_duty() else{continue;};
                if d.work.flight() && e.returned() && !e.hit() && !e.stopped() && e.stand_down.is_none(){
                    out.used(TRAIN,e.job.day,&p.ship,1,"次甲板考核合格");
                    if d.work==Work::Test(3){out.installed(TRAIN,e.job.day,&p.ship,format!("舰机{}号机组合格",p.slot));}
                }
            }
        }
    }
}
