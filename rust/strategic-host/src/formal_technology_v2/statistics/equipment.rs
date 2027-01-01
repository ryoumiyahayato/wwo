//! A dedicated statistics room. ENIAC (1946) and EDSAC (1949) are sizing
//! references only. Material split, fitting days and throughput are game
//! estimates. Tubes are assembled on site, never added to market stock.
use super::*;
const TECH:&str="electronic_computers";
const POWER:&str="electricity_service";
const HOURS:i64=16;
#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Computer{
    pub(super) study:Option<i64>,
    pub(super) last_run:Option<i64>,
    pub(super) permit:Option<Order>,
    build:Vec<Job>,
}
#[derive(Debug,Copy,Clone,PartialEq,Eq,Serialize,Deserialize)]
enum Model{Hall,Compact}
impl Model{
    fn year(self)->i64{if self==Self::Hall{1946}else{1949}}
    fn steps(self)->usize{if self==Self::Hall{56}else{8}}
    fn name(self)->&'static str{if self==Self::Hall{"1946型 · 167㎡ · 17468管 · 150kW"}else{"1949型 · 20㎡ · 3000管 · 12kW"}}
    fn energy(self)->i64{if self==Self::Hall{1200}else{96}}
    fn lots(self,i:usize)->Vec<(&'static str,i64)>{
        if i==self.steps(){return vec![("paper",2),(POWER,self.energy())];}
        // Room from the 46 m² building bill. Equipment alone: 27t and
        // 3t incl. 3.5 kg per milli of machinery. Never buy tubes twice.
        let (area,steel,copper,glass,parts)=if self==Self::Hall{
            (167,15_000,1800,1800,2400)
        }else{(20,1600,300,400,200)};
        let room=|kg:i64|(area*kg+45)/46;
        let (n,j)=(self.steps() as i64,i as i64);
        let mut v=vec![("timber",room(650)),("lumber",room(1900)),("cement",room(1200)),
            ("glass",room(110)+glass),("steel",room(85)+steel),("copper",copper),("machinery",parts)];
        for (_,q) in &mut v{*q=*q*(j+1)/n-*q*j/n;}
        v.push((POWER,3));
        v
    }
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Order{
    signer:String,pub(super) day:i64,model:Model,pub(super) run:Option<i64>,limit:i64,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Job{
    model:Model,pub(super) day:i64,rate:i64,prices:Vec<i64>,order:Option<Order>,
}
impl Job{
    fn cost(&self)->Option<i64>{
        self.prices.iter().try_fold(self.rate.checked_mul(HOURS)?,|t,&p|t.checked_add(p))
    }
    fn stamp(&self,o:&str,s:&Site,index:usize,run:Option<i64>)->String{
        format!("{o}:{}:{}:{:?}:{index}:{run:?}",s.center,s.pool,self.model)
    }
    pub(super) fn clear(&self,l:&Ledger,o:&str)->bool{
        let id=batch(o,self.day);
        !l.disputed(&id) && !l.disputed(&format!("{id}:pay"))
            && (0..self.prices.len()).all(|i|!l.disputed(&format!("{id}:input:{i}")))
    }
}
impl Computer{
    pub(super) fn pinned(&self,f:&File)->bool{self.study==Some(f.filed)||self.last_run==Some(f.filed)}
    pub(super) fn clean(&self,l:&Ledger,o:&str)->bool{self.build.iter().all(|j|j.clear(l,o))}
    pub(super) fn jobs(&self)->impl Iterator<Item=&Job>{self.build.iter()}
    fn model(&self,day:i64)->Model{
        self.build.first().map(|j|j.model).or_else(||self.permit.as_ref().map(|p|p.model))
            .unwrap_or(if crate::calendar::date_at_day(day).0>=1949{Model::Compact}else{Model::Hall})
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn computer_adoption(&self,o:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        let Some(b)=self.technology_v2.statistics.bureaus.get(o) else{return};
        let c=&b.computer;
        if let Some(p)=&c.permit{
            out.signed(TECH,p.day,b.site.center.clone(),if p.run.is_some(){"统计机核算"}else{"专室与装机"});
        }
        let Some(j)=c.build.last() else{return};
        if !c.clean(&self.ledger,o) || c.build.len()!=j.model.steps(){return;}
        out.installed(TECH,j.day,b.site.center.clone(),j.model.name());
        if let Some(f)=b.queue.iter().find(|f|Some(f.filed)==c.last_run && f.clear(&self.ledger,o)){
            if let Some(run)=&f.machine{
                out.used(TECH,run.day,b.site.center.clone(),(f.checks()-4*(f.work.len()-f.entry())) as i64,"项对照");
            }
        }
    }
    pub(super) fn validate_machine<'a>(&self,o:&str,b:&'a Bureau,used:&mut BTreeSet<(&'a String,i64)>)->io::Result<()>{
        let bad=||invalid("统计专室与装机、实付机核或签令不符");
        let c=&b.computer;
        let s=&b.site;
        let now=self.clock.current_day();
        let l=&self.ledger;
        let payer=format!("account:treasury:{o}");
        let worker=l.opening_class_account(&s.center,0)?;
        let seller=Ledger::market_account_id(&s.market);
        let model=c.model(now);
        let valid=|p:&Order| (1..=now).contains(&p.day) && self.person_profile(&p.signer).is_ok()
            && (1..=MAX_AMOUNT).contains(&p.limit) && p.model==model && self.technology_known_by(o,TECH,p.day)
            && crate::calendar::date_at_day(p.day+1).0>=model.year();
        if c.build.len()>model.steps() || c.study.is_some_and(|k|!b.queue.iter().any(|f|f.filed==k && f.work.len()>=f.entry()))
            || b.queue.iter().rev().find(|f|f.machine.is_some()).map(|f|f.filed)!=c.last_run
            || c.permit.as_ref().is_some_and(|p|b.stop || b.permit.is_some() || !valid(p) || now-p.day>TERM
                || p.run.is_some()!=(c.build.len()==model.steps()) || p.run.is_some_and(|k|!b.queue.iter().any(|f|
                    f.filed==k && !f.finished() && now-k<=KEEP && f.work.len()>=f.entry() && f.required()-f.work.len()>=2
                    && f.work.last().is_some_and(|w|w.day<=p.day)))){return Err(bad());}
        let mut prior=0;
        for (j,idx,run) in c.build.iter().enumerate().map(|(i,j)|(j,i,None))
            .chain(b.queue.iter().filter_map(|f|f.machine.as_ref().map(|j|(j,c.build.len(),Some(f))))){
            let lots=model.lots(idx);
            if j.model!=model || j.day<=prior || j.day>now || crate::calendar::date_at_day(j.day).0<model.year()
                || !self.technology_known_by(o,TECH,j.day-1) || !(1..=1_000_000).contains(&j.rate)
                || j.prices.len()!=lots.len() || j.prices.iter().any(|&p|p<=0) || !used.insert((&s.pool,j.day))
                || j.cost().is_none_or(|t|t>MAX_AMOUNT){return Err(bad());}
            let key=run.map(|f|f.filed);
            if let Some(f)=run{
                if idx!=model.steps() || f.work.len()<f.entry() || f.required()-f.work.len()<2
                    || f.work.last().is_none_or(|w|w.day>=j.day) || j.day-f.filed>KEEP{return Err(bad());}
            }
            if j.order.as_ref().is_some_and(|p|!valid(p) || p.run!=key || !(1..=TERM).contains(&(j.day-p.day))
                || j.cost().unwrap()>p.limit || run.is_some_and(|f|f.work.last().unwrap().day>p.day)){return Err(bad());}
            let id=batch(o,j.day);
            let pay=format!("{id}:pay");
            if !l.has_payment_batch(&id) || l.payment_minute(&pay)!=Some(j.day*MINUTES_PER_DAY)
                || !l.has_payment(&pay,&payer,&worker,j.rate*HOURS,"wage",&j.stamp(o,s,idx,key)){return Err(bad());}
            for (i,&(g,_)) in lots.iter().enumerate(){
                let item=format!("{id}:input:{i}");
                if l.payment_minute(&item)!=Some(j.day*MINUTES_PER_DAY)
                    || !l.has_payment(&item,&payer,&seller,j.prices[i],"goods",g){return Err(bad());}
            }
            prior=j.day;
        }
        Ok(())
    }
    pub(super) fn machine_choices(&self,o:&str,b:&Bureau,d:i64,v:&mut Vec<(String,String)>){
        let c=&b.computer;
        let model=c.model(d+1);
        if !self.technology_known_by(o,TECH,d){return;}
        v.push((String::new(),format!("{} · 专室与机器已付{}/{}班 · 原型量纲参照，工料与核算能力按游戏估算。只核已录入同档原表，原机不换型。",model.name(),c.build.len(),model.steps())));
        if let Some(p)=&c.permit{
            v.push(("cancel-machine".into(),format!("撤销第{}日机房签令 · 保留已付工程",p.day)));
            return;
        }
        let Some((j,run))=self.machine_quote(o,b,d+1,false) else{return};
        let limit=j.cost().unwrap();
        let n=model.steps()-c.build.len();
        let purpose=if let Some(f)=run{
            format!("第{f}日报表机核1班 · 纸带2千分单位、电{}kWh",model.energy())
        }else{
            format!("建造专室及装机 · 余{n}班 · 每班另购工料和3kWh电，最末班验收")
        };
        v.push((format!("machine:{model:?}:{n}:{run:?}:{limit}"),format!("签{purpose} · 两名专员各8小时，28日内每班最多{limit}分，缺料或电力不足停付")));
    }
    pub(super) fn order_machine(&mut self,o:&str){
        let day=self.clock.current_day();
        let b=&self.technology_v2.statistics.bureaus[o];
        let (j,run)=self.machine_quote(o,b,day+1,false).unwrap();
        let permit=Order{signer:self.player.clone(),day,model:j.model,run,limit:j.cost().unwrap()};
        self.technology_v2.statistics.bureaus.get_mut(o).unwrap().computer.permit=Some(permit);
    }
    pub(super) fn machine_shift(&self,o:&str,b:&Bureau,day:i64)->Option<(Job,Option<i64>)>{
        let (mut j,run)=self.machine_quote(o,b,day,true)?;
        let total=j.cost()?;
        if self.player_directs(o){
            let p=b.computer.permit.as_ref()?;
            if p.signer!=self.player || !self.public_works_authorized(o,Some(&p.signer))
                || !(1..=TERM).contains(&(day-p.day)) || p.run!=run || total>p.limit{return None;}
            j.order=Some(p.clone());
        }else{
            if b.computer.permit.is_some() || !self.public_works_authorized(o,None)
                || self.fiscal_standing(o).is_none_or(|s|s.under_pressure)
                || total>self.discretionary_cash(o)/TERM{return None;}
            if run.is_none(){
                if !b.queue.iter().any(|f|day-f.filed<=KEEP && f.required()>TERM as usize && f.work.len()>=f.entry())
                    || b.front(day).is_some_and(|f|f.work.len()<f.entry() || day%2==0){return None;}
            }else{
                let f=b.front(day)?;
                let (rate,paper)=self.statistics_quote(o,b,f,day)?;
                if total>=(rate*HOURS+paper).saturating_mul((f.required()-f.work.len()) as i64){return None;}
            }
        }
        Some((j,run))
    }
    pub(super) fn pay_machine(&mut self,o:&str,day:i64)->io::Result<bool>{
        let b=&self.technology_v2.statistics.bureaus[o];
        let Some((j,run))=self.machine_shift(o,b,day) else{return Ok(false)};
        let s=&b.site;
        let idx=b.computer.build.len();
        let lots=j.model.lots(idx);
        let id=batch(o,day);
        let payer=format!("account:treasury:{o}");
        let worker=self.ledger.opening_class_account(&s.center,0)?;
        let seller=Ledger::market_account_id(&s.market);
        let wage=j.rate*HOURS;
        let goods=j.cost().unwrap()-wage;
        if self.ledger.has_payment_batch(&id) || self.ledger.retired_order(&id)
            || self.ledger.room_for_receipt(&worker).unwrap_or(0)<wage
            || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<goods
            || self.macro_economy.local[&s.center].receipts_due>MAX_AMOUNT-goods{return Ok(false);}
        let stamp=j.stamp(o,s,idx,run);
        let pay=format!("{id}:pay");
        let ids=(0..lots.len()).map(|i|format!("{id}:input:{i}")).collect::<Vec<_>>();
        let mut legs=vec![PaymentLeg{id:&pay,from:&payer,to:&worker,amount:wage,kind:"wage",reference:&stamp}];
        for (i,&(g,_)) in lots.iter().enumerate(){
            legs.push(PaymentLeg{id:&ids[i],from:&payer,to:&seller,amount:j.prices[i],kind:"goods",reference:g});
        }
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&s.unit,&s.center,&lots,|prices|{
            if prices!=j.prices.as_slice(){return Err(invalid("统计机房当日报价已变"));}
            ledger.with_market_seller(&s.market,|l|l.batch_payment(&id,&legs,day*MINUTES_PER_DAY,&BTreeMap::new()))
        })?;
        let b=self.technology_v2.statistics.bureaus.get_mut(o).unwrap();
        if let Some(key)=run{
            b.queue.iter_mut().find(|f|f.filed==key).unwrap().machine=Some(j);
            b.computer.last_run=Some(key);
            b.queue.retain(|f|day-f.filed<=KEEP || b.computer.pinned(f));
            b.computer.permit=None;
        }else{
            let done=idx+1==j.model.steps();
            b.computer.build.push(j);
            if done{b.computer.permit=None;}
        }
        Ok(true)
    }
    pub(in crate::formal_bootstrap) fn computer_study(&self,o:&str,day:i64,live:bool)->bool{
        let Some(b)=self.technology_v2.statistics.bureaus.get(o) else{return false};
        if live && (b.stop || !self.statistics_right(o,&b.site) || !self.clerks(&b.site.pool,day)){return false;}
        b.queue.iter().any(|f|(1..=KEEP).contains(&day.saturating_sub(f.filed))
            && f.entry().checked_sub(1).and_then(|i|f.work.get(i)).is_some_and(|w|w.day<=day)
            && if live{!f.finished() && f.clear(&self.ledger,o) && f.valid_places(self,o,&b.site.unit)}
                else{b.computer.study==Some(f.filed)})
    }
    pub(in crate::formal_bootstrap) fn pin_computer_study(&mut self,o:&str){
        let day=self.clock.current_day();
        let b=&self.technology_v2.statistics.bureaus[o];
        let key=b.queue.iter().find(|f|(1..=KEEP).contains(&(day-f.filed)) && f.work.len()>=f.entry()
            && !f.finished() && f.clear(&self.ledger,o) && f.valid_places(self,o,&b.site.unit)).map(|f|f.filed);
        let b=self.technology_v2.statistics.bureaus.get_mut(o).unwrap();
        b.computer.study=key;
        b.queue.retain(|f|day-f.filed<=KEEP || b.computer.pinned(f));
    }
    fn machine_quote(&self,o:&str,b:&Bureau,day:i64,live:bool)->Option<(Job,Option<i64>)>{
        let c=&b.computer;
        let s=&b.site;
        let model=c.model(day);
        let i=c.build.len();
        if i>model.steps() || b.stop || b.permit.is_some() || !self.statistics_right(o,s)
            || !self.technology_known_by(o,TECH,day-1) || crate::calendar::date_at_day(day).0<model.year()
            || !self.clerks(&s.pool,day) || self.military_pay_overdue(o) || !c.clean(&self.ledger,o)
            || self.org_registry.allocation.stopped(o,"housing")
            || !self.local_utility_shift(&s.center,if live{day}else{day-1}){return None;}
        let run=if i==model.steps(){
            let f=b.front(day)?;
            if f.work.len()<f.entry() || f.required()-f.work.len()<2 || !f.clear(&self.ledger,o)
                || !f.valid_places(self,o,&s.unit){return None;}
            Some(f.filed)
        }else{
            if !b.queue.iter().any(|f|day-f.filed<=KEEP && f.work.len()>=f.entry()
                && f.clear(&self.ledger,o) && f.valid_places(self,o,&s.unit)){return None;}
            None
        };
        let row=self.macro_economy.local.get(&s.center)?;
        let rate=row.paid_sector_work(day*MINUTES_PER_DAY)[1].0.filter(|n|(1..=1_000_000).contains(n))?;
        let mut prices=Vec::new();
        for (g,q) in model.lots(i){
            if self.org_registry.allocation.stopped(o,g){return None;}
            let cost=if g==POWER && !live{
                (row.goods.get(g)?.price_centimes.checked_mul(q)?.checked_add(999)?/1000).max(1)
            }else{
                if g==POWER && self.macro_economy.public_kwh(&s.center)<q{return None;}
                self.macro_economy.construction_input_quote(&s.unit,&s.center,g,q).ok()?
            };
            if cost<=0{return None;}
            prices.push(cost);
        }
        let job=Job{model,day,rate,prices,order:None};
        let total=job.cost()?;
        let payer=format!("account:treasury:{o}");
        let available=self.discretionary_cash(o).saturating_sub(i64::try_from(self.wages.unpaid_for(&payer)).ok()?)
            .min(self.ledger.opening_cash_available(&payer).ok()?);
        if total>available || total>MAX_AMOUNT{return None;}
        Some((job,run))
    }
}
