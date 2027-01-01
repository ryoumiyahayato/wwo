use super::*;
use crate::formal_bootstrap::navy::{Screen,FleetVoyage,NavalStation,StationPass};
pub(super) const GROUP:&str="carrier_task_groups";

#[derive(Serialize,Deserialize,Default)]
#[serde(default,deny_unknown_fields)]
pub(in crate::formal_bootstrap::army::aviation) struct Cruise{
    released:Option<i64>,seen:Option<StationPass>,avoided:bool,extra:Vec<Extension>,inspection:Option<[u16;2]>,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Extension{through:i64,minute:i64,signer:Option<String>}

impl Job{
    pub(in crate::formal_bootstrap::army::aviation) fn group(&self)->Option<(&str,&Screen)>{
        let p=self.deck()?;
        match &p.task{Cover(_,s)=>Some((&p.ship,s)),_=>None}
    }
    pub(in crate::formal_bootstrap::army::aviation) fn sailing(&self,w:&InitialWorld)->Option<[FleetVoyage;2]>{
        let (cv,s)=self.group()?;
        s.orders(w,cv,&self.owner,self.day)
    }
    pub(in crate::formal_bootstrap::army::aviation) fn paid_hours(&self)->i64{
        self.hours()*self.group().map_or(1,|(_,s)|s.days())
    }
}
impl Entry{
    pub(in crate::formal_bootstrap::army::aviation) fn open_duty(&self,day:i64)->bool{
        self.embarked() || self.arrears(day).is_some()
    }
    pub(in crate::formal_bootstrap::army::aviation) fn next_allowed_day(&self,now:i64)->i64{
        self.cruise.as_ref().map_or(self.job.day,|c|c.released.unwrap_or(now))
    }
    pub(in crate::formal_bootstrap::army::aviation) fn activity_day(&self)->i64{
        self.job.group().map_or(self.job.day,|(_,s)|s.launch(self.job.day)/DAY)
    }
    pub(in crate::formal_bootstrap::army::aviation) fn embarked(&self)->bool{
        self.cruise.as_ref().is_some_and(|r|r.released.is_none())
    }
    fn wage_end(&self)->Option<i64>{
        Some(self.cruise.as_ref()?.extra.last().map_or(self.job.day+self.job.group()?.1.days()-1,|e|e.through))
    }
    fn extension_id(&self,end:i64)->String{format!("{}:delayed:{end}",self.job.batch())}
    pub(in crate::formal_bootstrap::army::aviation) fn extension_ids(&self)->impl Iterator<Item=String>+'_{
        self.cruise.iter().flat_map(|c|c.extra.iter().map(|x|self.extension_id(x.through)))
    }
    fn arrears(&self,today:i64)->Option<(String,i64,i64)>{
        let end=self.cruise.as_ref()?.released.unwrap_or(today);
        let n=end-self.wage_end()?;
        (n>0).then_some((self.extension_id(end),self.job.hours().checked_mul(n)?.checked_mul(self.rate)?,end))
    }
    pub(in crate::formal_bootstrap::army::aviation) fn cover_position(&self,t:i64)->Option<Point>{
        let (_,s)=self.job.group()?;
        let [a,z]=self.wheels()?;
        (a<=t && t<z && self.stand_down.as_ref().is_none_or(|x|t<x.at)).then_some(s.point)
    }
    pub(in crate::formal_bootstrap::army::aviation) fn cover_note(&self,day:i64)->String{
        let Some(c)=&self.cruise else{return String::new();};
        let mut text=c.released.map_or_else(||" · 班组在舰".to_owned(),|d|format!(" · 第{d}日返港离舰"));
        if let Some(p)=&c.seen{text+=&format!(" · 已回报{}",p.ship);}
        if c.avoided{text+=" · 已据该报规避一次";}
        if let Some((_,n,_))=self.arrears(day){text+=&format!(" · 迟归欠薪{n}");}
        text
    }
    pub(in crate::formal_bootstrap::army::aviation) fn valid_cruise(&self,w:&InitialWorld,day:i64)->bool{
        let j=&self.job;
        let Some((cv,s))=j.group() else{return self.cruise.is_none();};
        let Some(c)=&self.cruise else{return false;};
        let Some(f)=w.naval_fleets().get(cv) else{return false;};
        if !s.record(w,cv,&j.owner,j.day) || c.inspection.is_some()!=self.flew()
            || c.inspection.is_some_and(|h|h.iter().any(|p|!(7000..=10000).contains(p)))
            || c.released.is_some_and(|d|d<=self.activity_day() || d>day)
            || c.released.is_none() && f.voyage.is_none() && matches!(&f.station,NavalStation::Port(k) if *k==f.home_port_id)
            || c.seen.as_ref().is_some_and(|p|!self.returned() || self.stopped() || self.stand_down.is_some()
                || !p.matches(w,s,self.activity_day()) || w.naval_fleets().get(&p.ship).is_none_or(|a|a.government==j.owner))
            || c.avoided && (c.seen.is_none() || self.activity_day()>=day){return false;}
        let Ok(worker)=w.ledger.opening_class_account(&j.workplace().center,0) else{return false;};
        let payer=format!("account:treasury:{}",j.owner);
        let mut last=j.day+s.days()-1;
        for x in &c.extra{
            let id=self.extension_id(x.through);
            if x.through<=last || x.through>c.released.unwrap_or(day) || x.minute/DAY<x.through || x.minute>w.clock.snapshot().total_minutes
                || x.signer.as_ref().is_some_and(|s|s.is_empty()) || w.ledger.payment_minute(&id)!=Some(x.minute)
                || !w.ledger.has_payment(&id,&payer,&worker,(x.through-last)*j.hours()*self.rate,"wage",&j.batch()){return false;}
            last=x.through;
        }
        true
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn naval_group_record(&self,o:&str,day:i64)->bool{
        self.armies.air.logs.values().flatten().any(|e|e.job.owner==o && e.job.day<day && e.returned()
            && !e.stopped() && e.stand_down.is_none() && e.job.deck().is_some_and(|p|
                matches!(&p.task,OnDeck(d) if d.work==Work::Test(3))))
    }
    pub(in crate::formal_bootstrap) fn naval_group_site(&self,o:&str)->bool{
        let day=self.clock.current_day();
        crate::calendar::date_at_day(day).0>=1942 && self.naval_group_record(o,day)
            && self.training_jobs(o,day+1,true).iter().any(|j|j.group().is_some())
    }
    pub(in crate::formal_bootstrap) fn group_workers(&self,skilled:bool)->impl Iterator<Item=&String>{
        self.armies.air.logs.values().filter_map(|l|l.last()).filter(|r|r.embarked()).flat_map(move|r|{
            let [a,b,c,_]=r.job.crew();
            std::iter::repeat(r.job.crew_pool()).take((if skilled{b+c}else{a}) as usize)
        })
    }
    pub(in crate::formal_bootstrap) fn embarked_workers(&self,pool:&str)->[u64;3]{
        let mut counts=[0;3];
        for r in self.armies.air.logs.values().filter_map(|l|l.last()).filter(|r|r.embarked() && r.job.crew_pool()==pool){
            for (n,m) in counts.iter_mut().zip(r.job.crew()){*n+=m as u64;}
        }
        counts
    }
    pub(in crate::formal_bootstrap) fn reserve_deck_crews(&self,local:&mut BTreeMap<String,LocalInputs>){
        for r in self.armies.air.logs.values().filter_map(|l|l.last()).filter(|r|r.embarked()){
            let b=r.job.workplace();
            if let Some(i)=local.get_mut(&b.center){
                let h=r.job.hours() as f64;
                i.hours=(i.hours-h).max(0.);
                if let Some(n)=i.resources.district_budget(b.d){*n=(*n-h).max(0.);}
            }
        }
    }
    pub(in crate::formal_bootstrap::army::aviation) fn extra_rows(&self,o:&str,rows:&mut Vec<(String,String)>){
        for r in self.armies.air.logs.values().flatten().filter(|e|e.job.owner==o){
            if let Some((id,n,_))=r.arrears(self.clock.current_day()){
                rows.push((format!("watch:delay:{id}:{n}"),format!("补付{}迟归班薪{} · 不借贷",r.job.group().unwrap().0,n)));
            }
        }
    }
    pub(in crate::formal_bootstrap::army::aviation) fn pay_delay(&mut self,o:&str,key:&str,manual:bool)->io::Result<()>{
        let day=self.clock.current_day();
        if self.player_directs(o)!=manual || !self.public_works_authorized(o,manual.then_some(self.player.as_str()))
            || !manual && (self.government_cabinet(o).is_some_and(|g|g.leader.as_ref()==Some(&self.player))
                || !self.fiscal_standing(o).is_some_and(|s|!s.under_pressure)){return Ok(());}
        let Some((i,k,id,amount,through))=self.armies.air.logs.iter().find_map(|(k,v)|v.iter().enumerate().find_map(|(i,r)|{
            let (id,n,d)=r.arrears(day)?;
            (r.job.owner==o && (key==format!("watch:delay:{id}:{n}") || !manual && key==id)).then_some((i,k.clone(),id,n,d))
        })) else{return Ok(());};
        let r=&self.armies.air.logs[&k][i];
        let rate=r.rate;
        let payer=self.ledger.treasury_account(o)?;
        let worker=self.ledger.opening_class_account(&r.job.workplace().center,0)?;
        let reference=r.job.batch();
        let minute=self.clock.snapshot().total_minutes;
        if !r.clear(self) || self.ledger.retired_order(&id) || self.ledger.payment(&id).is_some()
            || self.ledger.default_account(o).is_none_or(|a|a.available<amount
                || i128::from(amount)+i128::from(self.wages.unpaid_for(a.account_id))>i128::from(self.discretionary_cash(o)))
            || self.ledger.room_for_receipt(&worker).unwrap_or(0)<amount{
            return if manual{Err(invalid("补薪单存疑、余额或收款额度不足"))}else{Ok(())};
        }
        if let Err(e)=self.review_budget_bill(o,Bill::Army((amount as u64).div_ceil(rate as u64*8))){
            return if !manual && is_veto(&e){Ok(())}else{Err(e)};
        }
        self.ledger.transfer(&id,&payer,&worker,amount,minute,"wage",&reference)?;
        self.armies.air.logs.get_mut(&k).unwrap()[i].cruise.as_mut().unwrap().extra.push(Extension{
            through,minute,signer:manual.then(||self.player.clone())});
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn return_groups(&mut self,day:i64)->io::Result<()>{
        let mut orders=Vec::new();
        let mut release=Vec::new();
        let mut due=Vec::new();
        for (key,v) in &self.armies.air.logs{
            if let Some(r)=v.last().filter(|e|e.cruise.is_some()){
                let j=&r.job;
                if !self.player_directs(&j.owner){
                    if let Some((id,_,_))=r.arrears(day){due.push((j.owner.clone(),id));}
                }
                if !r.embarked() || day<=r.activity_day(){continue;}
                let Some((cv,s))=j.group() else{continue;};
                if self.naval_fleets().get(cv).is_some_and(|f|f.voyage.is_none() && matches!(&f.station,NavalStation::Port(k) if *k==f.home_port_id)){
                    release.push(key.clone());
                }else{orders.push((s.clone(),j.owner.clone(),cv.to_owned(),j.day));}
            }
        }
        for (s,o,cv,start) in orders{s.return_orders(self,&o,&cv,start);}
        for key in release{self.armies.air.logs.get_mut(&key).unwrap().last_mut().unwrap().cruise.as_mut().unwrap().released=Some(day);}
        for (o,id) in due{self.pay_delay(&o,&id,false)?;}
        Ok(())
    }
}
impl Entry{
    pub(in crate::formal_bootstrap::army::aviation) fn inspection(&self,w:&InitialWorld)->Option<[u16;2]>{
        let (cv,s)=self.job.group()?;
        s.status(w,cv,&self.job.owner,self.job.day)
    }
    pub(in crate::formal_bootstrap::army::aviation) fn group_live(&self,w:&InitialWorld)->bool{
        let Some(c)=self.cruise.as_ref() else{return false;};
        c.released.is_none() && self.inspection(w).is_some_and(|h|c.inspection.is_none_or(|v|v==h))
            && self.clear(w) && w.declared_opponent(&self.job.owner).is_some()
    }
    pub(in crate::formal_bootstrap::army::aviation) fn sign_inspection(&mut self,p:[u16;2]){
        self.cruise.as_mut().unwrap().inspection=Some(p);
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap::army::aviation) fn deck_reports(&mut self,t:i64){
        let mut reports=Vec::new();
        for (k,v) in &self.armies.air.logs{
            let Some(r)=v.last() else{continue;};
            if !r.embarked() || !r.returned() || r.stopped() || r.stand_down.is_some()
                || r.wheels().is_none_or(|[_,z]|z!=t) || !r.group_live(self){continue;}
            let Some((_,s))=r.job.group() else{continue;};
            if let Some(p)=self.observed_warships(s,&r.job.owner).next(){reports.push((k.clone(),p.clone()));}
        }
        for (k,id) in reports{
            self.armies.air.logs.get_mut(&k).unwrap().last_mut().unwrap().cruise.as_mut().unwrap().seen=Some(id);
        }
    }
    pub(in crate::formal_bootstrap) fn cover_loss(&mut self,cv:&str,id:&str,day:i64,loss:u16)->u16{
        let key=self.armies.air.logs.iter().find_map(|(k,v)|{
            let r=v.last()?;
            let c=r.cruise.as_ref()?;
            let p=c.seen.as_ref()?;
            let (ship,s)=r.job.group()?;
            (!c.avoided && p.ship==id && r.activity_day()+1==day && ship==cv
                && r.group_live(self) && self.observed_warships(s,&r.job.owner).any(|a|a==p)
                && v.iter().all(|x|x.clear(self))).then(||k.clone())
        });
        let Some(k)=key else{return loss;};
        self.armies.air.logs.get_mut(&k).unwrap().last_mut().unwrap().cruise.as_mut().unwrap().avoided=true;
        loss.saturating_sub((loss/10).min(100))
    }
    pub(super) fn group_adoption(&self,o:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(GROUP){return;}
        if let Some(p)=self.armies.air.orders.get(o).filter(|p|p.job.group().is_some()){
            out.signed(GROUP,p.job.day-1,p.job.workplace().center.clone(),p.job.label());
        }
        for v in self.armies.air.logs.values(){
            for r in v.iter().filter(|r|r.job.owner==o){
                if !r.clear(self){break;}
                let Some((cv,_))=r.job.group() else{continue;};
                if r.returned() && !r.stopped() && r.stand_down.is_none(){
                    out.used(GROUP,r.activity_day(),cv,1,"次编队空中掩护");
                }
            }
        }
    }
}
impl History{
    pub(super) fn ready_to_sail(&self)->bool{
        self.aboard && self.tests==3 && !self.damage && self.wear<3
    }
    pub(super) fn watch(&self)->Work{
        Work::Watch{fit:!self.armed,load:!self.loaded_gun}
    }
    pub(super) fn record_watch(&mut self,r:&Entry){
        self.armed=true;
        self.loaded_gun=r.challenge.is_none();
        if r.flew(){
            self.wear+=1;
            self.damage=r.hit() || r.leg==Some(sortie::Leg::Interrupted);
        }
    }
}
impl Work{
    pub(super) fn cover_lots(self)->Vec<(&'static str,i64)>{
        let Self::Watch{fit,load}=self else{unreachable!()};
        let mut v=vec![("paper",2)];
        // First embarkation fits one air mount and one dedicated wireless
        // set. Later sailings service the same equipment and retain unfired rounds.
        if fit{
            v.extend([("small_arms",1),("steel",18),("glass",3),("copper",10),("machinery",10)]);
        }else{
            v.extend([("glass",1),("copper",1),("machinery",1)]);
        }
        if load{v.push(("ammunition",1));}
        v
    }
}
impl Deck{
    pub(super) fn screen_label(&self,j:&Job,s:&Screen)->String{
        let [x,y]=s.point;
        let equip=match &self.task{
            Cover(d,_)=>match d.work{
                Work::Watch{fit:true,..}=>"首装枪架、无线电及一份弹",
                Work::Watch{load:true,..}=>"检修电台、补一份弹",
                _=>"检修电台、沿用余弹",
            },
            _=>"",
        };
        format!("与{}编队赴{} ({x:.4}°, {y:.4}°) · {equip} · 另用煤油1公斤供电 · 预付往返{}日班薪，迟归补薪 · 第{}日10:00到位后掩护30分钟，一次拦截，两舰按令返航",
            s.escort,s.edge,s.days(),s.launch(j.day)/DAY)
    }
}
