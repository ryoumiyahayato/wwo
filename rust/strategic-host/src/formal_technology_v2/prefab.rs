//! A district orders complete frame sets. Material and site labour are
//! paid together. An unconnected shell never enters the habitable stock.
use super::*;
#[path="prefab/works.rs"]
mod works;
use crate::formal_ledger::{Ledger,PaymentLeg,MAX_AMOUNT};
use crate::formal_macro::civic_upkeep::HOUSING_GOODS;

const SUBJECT:&str="prefabricated_housing";
const TERM:i64=28;
const ITEMS:[&str;7]=["timber","lumber","cement","glass","steel","copper","machinery"];

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Book {
    first:BTreeMap<String,Report>,
    sites:BTreeMap<AdminId,Report>,
    orders:BTreeMap<AdminId,Order>,
    shells:BTreeMap<AdminId,Set>,
    completed:BTreeMap<AdminId,Set>,
    #[serde(skip)] meters:BTreeSet<AdminId>,
}

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Report {
    d:AdminId,owner:String,center:String,market:String,day:i64,
    conventional:i64,rate:i64,need:u64,road:String,
}

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Order {owner:String,day:i64,limit:i64}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Set {
    job:Report,count:i64,permit:Option<Order>,cost:[i64;7],
    meter:Option<(i64,i64)>,
}

impl Book {
    pub(super) fn empty(&self)->bool{
        self.first.is_empty() && self.sites.is_empty() && self.orders.is_empty()
            && self.shells.is_empty() && self.completed.is_empty()
    }
}

impl Report {
    pub(super) fn standard(&self)->String{format!("housing:{}:{}:{}",self.center,self.d.index(),self.day)}
    fn title(&self)->String{format!("{} · 区{}",self.center,self.d.index())}
    fn payer(&self)->String{format!("account:treasury:{}",self.owner)}
    pub(super) fn clean(&self,l:&Ledger)->bool{
        let id=self.standard();
        !l.disputed(&id) && HOUSING_GOODS.into_iter().chain(["construction-pay"])
            .all(|g|!l.disputed(&format!("{id}:{g}")))
    }
}

impl Set {
    // Game work breakdown per 46 m² home: 64 hours in the jig, 112
    // for fitting incl. test preparation. Shared jig setup costs 48 hours.
    fn hours(&self)->i64{48+176*self.count}
    fn meter_limit(&self)->i64{self.job.rate*4*self.count}
    fn price(&self)->i64{self.job.rate*self.hours()+self.cost.iter().sum::<i64>()}
    fn batch(&self)->String{
        let r=&self.job;
        let auth=self.permit.as_ref().map_or_else(||"auto".into(),|o|format!("{}:{}",o.day,o.limit));
        format!("panels:{}:{}:{}:{}:{}:{}:{}:{auth}",r.standard(),r.owner,r.road,r.conventional,r.need,r.rate,self.count)
    }
    fn test(&self,day:i64)->String{format!("connect:{}:{day}",self.batch())}
    fn clear(&self,l:&Ledger)->bool{
        let b=self.batch();
        !l.disputed(&b) && ITEMS.into_iter().chain(["wage"]).all(|g|!l.disputed(&format!("{b}:{g}")))
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn panel_choices(&self,owner:&str)->Vec<(String,String)>{
        let day=self.clock.current_day();
        let mut rows=Vec::new();
        if !self.player_directs(owner) || !self.technology_known_by(owner,SUBJECT,day){return rows;}
        let b=&self.technology_v2.prefab;
        for (&d,o) in &b.orders{
            if o.owner==owner{
                rows.push((format!("{}:0",d.index()),format!("撤回区{}预制住宅签令 · 第{}日到期",d.index(),o.day+TERM)));
            }
        }
        for p in b.shells.values().filter(|p|p.job.owner==owner){
            rows.push((String::new(),format!("{} · {}户已付{}，未入房册。每期复核供水、道路及电厂实供，验线至多{}。",
                p.job.title(),p.count,p.price(),p.meter_limit())));
        }
        for (&d,r) in &b.sites{
            if r.owner!=owner || b.orders.get(&d).is_some_and(|o|o.owner==owner && day-o.day<=TERM)
                || b.shells.contains_key(&d) || !self.panel_site(r,day) {continue;}
            let cap=self.discretionary_cash(owner).max(0);
            let mut last=0;
            for limit in [cap/8,cap/2,cap]{
                if limit<=last {continue;}
                last=limit;
                rows.push((format!("{}:{limit}",d.index()),format!(
                    "{} · 签一批预制住宅，28日内下单，含验线上限{limit}。先修旧房。每户46㎡，原五材加铜线，验线实购2千瓦时。共用模具48工时，每户另付176工时，较原240工时法多交且单户省钱才买。",r.title())));
            }
        }
        rows
    }

    pub(in crate::formal_bootstrap) fn sign_panels(&mut self,owner:&str,key:&str)->io::Result<()>{
        if key.is_empty() || !self.panel_choices(owner).iter().any(|(k,_)|k==key){return Err(invalid("住宅签令条件已变"));}
        let (id,price)=key.split_once(':').unwrap();
        let d=AdminId::from_pixel(id.parse().unwrap()).unwrap();
        let limit=price.parse().unwrap();
        let orders=&mut self.technology_v2.prefab.orders;
        if limit==0 {orders.remove(&d);}
        else {orders.insert(d,Order{owner:owner.into(),day:self.clock.current_day(),limit});}
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn prefab_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(SUBJECT){return;}
        let b=&self.technology_v2.prefab;
        for (d,o) in &b.orders{
            if o.owner==owner && self.clock.current_day()-o.day<=TERM{
                out.signed(SUBJECT,o.day,format!("区{}",d.index()),"批量订购待核价");
            }
        }
        for p in b.shells.values().chain(b.completed.values()){
            if p.job.owner!=owner || !p.clear(&self.ledger){continue;}
            out.installed(SUBJECT,p.job.day,p.job.title(),format!("{}户构件已付并安装",p.count));
            if let Some((day,_))=p.meter{
                let id=p.test(day);
                if !self.ledger.disputed(&id) && !self.ledger.disputed(&format!("{id}:power")){
                    out.used(SUBJECT,day,p.job.title(),p.count,"户验收入册");
                }
            }
        }
    }

    pub(in crate::formal_bootstrap) fn panel_receipts(&self)->impl Iterator<Item=String>+'_{
        let b=&self.technology_v2.prefab;
        b.first.values().chain(b.sites.values()).map(Report::standard)
            .chain(b.shells.values().chain(b.completed.values()).flat_map(|p|
                std::iter::once(p.batch()).chain(p.meter.map(|(day,_)|p.test(day)))))
    }

    pub(in crate::formal_bootstrap) fn validate_prefab_panels(&self)->io::Result<()>{
        let b=&self.technology_v2.prefab;
        let day=self.clock.current_day();
        let l=&self.ledger;
        let base=|r:&Report|self.political_organization(&r.owner).is_some()
            && (1..=day).contains(&r.day) && crate::calendar::date_at_day(r.day).0>=1947
            && r.rate>0 && r.rate<=MAX_AMOUNT && (0..=100_000).contains(&r.conventional)
            && (r.conventional as u64)<r.need && self.housing_road_record(&r.road,r.d,r.day);
        let valid=|r:&Report|->Option<()>{
            if !base(r) || r.conventional==0{return None;}
            let batch=r.standard();
            let worker=l.opening_class_account(&r.center,0).ok()?;
            let wage=r.rate.checked_mul(240*r.conventional)?;
            let seller=Ledger::market_account_id(&r.market);
            let id=format!("{batch}:construction-pay");
            (l.has_payment_batch(&batch) && l.payment_minute(&id)==Some(r.day*MINUTES_PER_DAY)
                && l.has_payment(&id,&r.payer(),&worker,wage,"wage",&r.center)
                && HOUSING_GOODS.iter().all(|g|{
                    let id=format!("{batch}:{g}");
                    l.payment(&id).is_some_and(|v|v.amount>0 && v.minute==r.day*MINUTES_PER_DAY
                        && l.has_payment(&id,&r.payer(),&seller,v.amount,"goods",g))
                })).then_some(())
        };
        if b.first.iter().any(|(k,r)|k!=&r.owner || valid(r).is_none())
            || b.sites.iter().any(|(d,r)|r.d!=*d || valid(r).is_none()
                || b.first.get(&r.owner).is_none_or(|f|f.day>r.day))
            || b.orders.iter().any(|(d,o)|!(1..=day).contains(&o.day) || !(1..=MAX_AMOUNT).contains(&o.limit)
                || !self.technology_known_by(&o.owner,SUBJECT,o.day) || !b.sites.contains_key(d) || b.shells.contains_key(d)){
            return Err(invalid("预制住宅原工单或签令不符"));
        }
        for (pending,sets) in [(true,&b.shells),(false,&b.completed)]{
            for (d,p) in sets{
                let r=&p.job;
                if r.d!=*d || !base(r) || p.meter.is_none()!=pending || !(2..=100_000).contains(&p.count)
                    || p.count<=r.conventional || p.count as u64>r.need || !self.technology_known_by(&r.owner,SUBJECT,r.day-1)
                    || p.cost.iter().any(|n|!(1..=MAX_AMOUNT).contains(n))
                    || r.rate.checked_mul(p.count*240).is_none_or(|w|w>MAX_AMOUNT)
                    || p.cost[5]+p.cost[6]+p.meter_limit()>=(240*p.count-p.hours())*r.rate
                    || p.permit.as_ref().is_some_and(|o|o.owner!=r.owner || !(1..r.day).contains(&o.day)
                        || r.day-o.day>TERM || o.limit>MAX_AMOUNT || o.limit<p.price()+p.meter_limit()){
                    return Err(invalid("预制构件数量或造价不符"));
                }
                let id=p.batch();
                let worker=l.opening_class_account(&r.center,0)?;
                let seller=Ledger::market_account_id(&r.market);
                let wage=format!("{id}:wage");
                if !l.has_payment_batch(&id) || l.payment_minute(&wage)!=Some(r.day*MINUTES_PER_DAY)
                    || !l.has_payment(&wage,&r.payer(),&worker,r.rate*p.hours(),"wage",&r.center)
                    || ITEMS.into_iter().zip(p.cost).any(|(g,n)|!l.has_payment(&format!("{id}:{g}"),&r.payer(),&seller,n,"goods",g)){
                    return Err(invalid("预制构件付款不符"));
                }
                if let Some((at,n))=p.meter{
                    let test=p.test(at);
                    let key=format!("{test}:power");
                    if !(r.day..=day).contains(&at) || !(1..=p.meter_limit()).contains(&n)
                        || !l.has_payment_batch(&test) || l.payment_minute(&key)!=Some(at*MINUTES_PER_DAY)
                        || !l.has_payment(&key,&r.payer(),&seller,n,"goods","electricity_service"){
                        return Err(invalid("住宅通电验收单不符"));
                    }
                } else if b.completed.get(d).is_some_and(|old|old.meter.is_none_or(|(at,_)|at>=r.day)){
                    return Err(invalid("同一工地待验与已交付批次重叠"));
                }
            }
        }
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    pub(in crate::formal_bootstrap) fn buy_panel_sets(&mut self,owner:&str,d:AdminId,center:&str,day:i64,rate:i64,
        ordinary:i64,need:u64,hours:i64,room:i64,worker_room:i64,seller_room:i64,materials:[i64;5])->io::Result<Option<(i64,i64)>>{
        let b=&self.technology_v2.prefab;
        let Some(r)=b.sites.get(&d).filter(|r|r.owner==owner && r.center==center && r.day<day) else{return Ok(None)};
        let mut hi=(hours.saturating_sub(48)/176).min(need.min(100_000) as i64)
            .min((self.water_on(center,d,owner,day-1)/14) as i64);
        if hi<=ordinary.max(1) || b.shells.contains_key(&d) || !self.panel_site(r,day)
            || ITEMS.into_iter().chain(["electricity_service"]).any(|g|self.org_registry.allocation.stopped(owner,g))
            || !self.technology_known_by(owner,SUBJECT,day-1) || !self.local_utility_shift(center,day-1) {return Ok(None);}
        let mut permit=None;
        if self.player_directs(owner){
            let Some(order)=b.orders.get(&d).filter(|o|o.owner==owner && o.day<day && day-o.day<=TERM) else{return Ok(None)};
            permit=Some(order.clone());
        }
        let cap=permit.as_ref().map_or(room,|o|room.min(o.limit));
        let unit=self.macro_economy.local[center].unit.clone();
        let market=self.macro_economy.markets()[&unit].id.clone();
        let mut job=r.clone();
        job.day=day;job.need=need;job.conventional=ordinary;job.rate=rate;job.market=market.clone();
        let mut lo=ordinary.max(1);
        let mut best=None;
        while lo<hi {
            let n=lo+(hi-lo+1)/2;
            // Same five structural inputs. A reusable jig within this batch
            // costs 10 milli-sets, and each dwelling takes its own feeder.
            let lots:[(&str,i64);7]=std::array::from_fn(|i|(ITEMS[i],match i{
                5=>2*n,6=>10,_=>materials[i]*n,
            }));
            let mut quote=Set{job:job.clone(),count:n,permit:permit.clone(),cost:[0;7],meter:None};
            let price=lots.iter().enumerate().try_fold(0i64,|sum,(i,&(g,q))|{
                let v=self.macro_economy.construction_input_quote(&unit,center,g,q).ok().filter(|n|*n>0)?;
                quote.cost[i]=v;sum.checked_add(v)
            });
            if !price.is_some_and(|cost|cost<=seller_room && rate.checked_mul(quote.hours()+4*n)
                .is_some_and(|pay|pay<=cap-cost && quote.hours()*rate<=worker_room)){
                hi=n-1;continue;
            }
            lo=n;
            // Compare equal quantities, incl. the maximum connection bill.
            if quote.cost[5]+quote.cost[6]+quote.meter_limit()<(240*n-quote.hours())*rate {
                best=Some((quote,lots));
            }
        }
        let Some((p,lots))=best else{return Ok(None)};
        let payer=p.job.payer();
        let worker=self.ledger.opening_class_account(center,0)?;
        let seller=Ledger::market_account_id(&market);
        let id=p.batch();
        let tx=ITEMS.map(|g|format!("{id}:{g}"));
        let wage=format!("{id}:wage");
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&unit,center,&lots,|amounts|{
            if amounts!=p.cost.as_slice(){return Err(invalid("构件报价已变动"));}
            let mut rows=vec![PaymentLeg{id:&wage,from:&payer,to:&worker,amount:rate*p.hours(),kind:"wage",reference:center}];
            for ((id,g),&amount) in tx.iter().zip(ITEMS).zip(amounts){
                rows.push(PaymentLeg{id,from:&payer,to:&seller,amount,kind:"goods",reference:g});
            }
            ledger.with_market_seller(&market,|l|l.batch_payment(&id,&rows,day*MINUTES_PER_DAY,&BTreeMap::new()))
        })?;
        let paid=(p.hours(),p.price()+p.meter_limit());
        let b=&mut self.technology_v2.prefab;
        b.orders.remove(&d);b.shells.insert(d,p);b.meters.insert(d);
        Ok(Some(paid))
    }

    pub(in crate::formal_bootstrap) fn connect_panels(&mut self,day:i64)->io::Result<()>{
        for d in std::mem::take(&mut self.technology_v2.prefab.meters){
            let Some(p)=self.technology_v2.prefab.shells.get(&d) else{continue};
            let r=&p.job;
            let center=&r.center;
            let Some(m)=self.macro_economy.local.get(center) else{continue};
            let n=p.count as u64;
            if self.water_on(center,d,&r.owner,day)<14*n || !p.clear(&self.ledger)
                || self.housing_road(&r.owner,d,day,Some(&r.road)).is_none()
                || m.housing.as_ref().and_then(|h|h.districts.get(&d)).is_none_or(|h|h.build_room()<n)
                || !self.local_utility_shift(center,day) {continue;}
            let unit=m.unit.clone();
            let market=self.macro_economy.markets()[&unit].id.clone();
            if market!=r.market {continue;}
            let payer=r.payer();
            let seller=Ledger::market_account_id(&market);
            let good="electricity_service";
            // Catalogue unit MWh. Allow 2 kWh for each dwelling's loaded test.
            let qty=p.count*2;
            if self.org_registry.allocation.stopped(&r.owner,good){continue;}
            let Ok(amount)=self.macro_economy.construction_input_quote(&unit,center,good,qty) else{continue};
            if amount<=0 || amount>p.meter_limit() || amount>self.discretionary_cash(&r.owner)
                || self.ledger.opening_cash_available(&payer)?<amount || m.receipts_due>MAX_AMOUNT-amount
                || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<amount {continue;}
            let id=p.test(day);
            let payment=format!("{id}:power");
            let ledger=&mut self.ledger;
            self.macro_economy.purchase_construction_inputs(&unit,center,&[(good,qty)],|prices|{
                if prices!=[amount] {return Err(invalid("住宅验线报价变动"));}
                ledger.with_market_seller(&market,|l|l.batch_payment(&id,&[PaymentLeg{id:&payment,
                    from:&payer,to:&seller,amount,kind:"goods",reference:good}],day*MINUTES_PER_DAY,&BTreeMap::new()))
            })?;
            let h=self.macro_economy.local.get_mut(center).unwrap().housing.as_mut().unwrap();
            let house=h.districts.get_mut(&d).unwrap();
            let prior=house.crowded_residents();
            house.build(n);
            h.crowded_residents=h.crowded_residents.saturating_sub(prior-house.crowded_residents());
            let b=&mut self.technology_v2.prefab;
            let mut paid=b.shells.remove(&d).unwrap();
            paid.meter=Some((day,amount));b.completed.insert(d,paid);
        }
        Ok(())
    }
    fn water_on(&self,center:&str,d:AdminId,owner:&str,day:i64)->u64{
        self.macro_economy.local.get(center).and_then(|m|m.town_works.get(&d))
            .filter(|w|w.sponsor[0].as_deref()==Some(owner) && w.construction_paid[0]>0
                && w.service_day.is_some_and(|s|{
                    let id=format!("municipality:{}:{s}:0",d.index());
                    self.ledger.has_payment_batch(&id) && !self.ledger.disputed(&id)
                        && !self.ledger.disputed(&format!("{id}:coal")) && !self.ledger.disputed(&format!("{id}:pay"))
                })).map_or(0,|w|w.deliveries(day)[0])
    }

    pub(in crate::formal_bootstrap) fn note_housing_shortfall(&mut self,d:AdminId,owner:&str,center:&str,market:&str,
        day:i64,rate:i64,n:i64,need:u64){
        if n<=0 || n as u64>=need || crate::calendar::date_at_day(day).0<1947
            || self.water_on(center,d,owner,day-1)<28 {return;}
        let Some(road)=self.housing_road(owner,d,day,None) else{return};
        if !self.local_utility_shift(center,day-1){return;}
        let r=Report{d,owner:owner.into(),center:center.into(),market:market.into(),day,conventional:n,rate,need,road};
        self.observe_housing_work(&r);
        let b=&mut self.technology_v2.prefab;
        b.first.entry(owner.into()).or_insert_with(||r.clone());
        b.sites.insert(d,r);
    }

    fn panel_site(&self,r:&Report,day:i64)->bool{
        day>=r.day && day-r.day<=TERM*4 && r.clean(&self.ledger)
            && self.housing_road(&r.owner,r.d,day,Some(&r.road)).is_some()
            && self.water_on(&r.center,r.d,&r.owner,day).max(self.water_on(&r.center,r.d,&r.owner,day-1))>=28
            && self.macro_economy.local.get(&r.center).and_then(|m|m.housing.as_ref())
                .and_then(|h|h.districts.get(&r.d)).is_some_and(|h|h.shortage()>=2)
    }

    pub(in crate::formal_bootstrap) fn panel_study(&self,owner:&str,day:i64,live:bool)->bool{
        let b=&self.technology_v2.prefab;
        b.first.get(owner).is_some_and(|r|r.owner==owner && r.day<=day)
            && (!live || b.sites.values().any(|r|r.owner==owner && self.panel_site(r,day)
                && (self.local_utility_shift(&r.center,day) || self.local_utility_shift(&r.center,day-1))))
    }

    pub(in crate::formal_bootstrap) fn panel_reserve(&mut self,owner:&str,d:AdminId,center:&str,day:i64,available:i64)->(u64,i64){
        let b=&mut self.technology_v2.prefab;
        let Some(p)=b.shells.get(&d) else{return (0,0)};
        let reserve=if p.job.day<day && p.job.owner==owner && p.job.center==center && available>=p.meter_limit()
            && b.meters.insert(d) {p.meter_limit()} else {0};
        (p.count as u64,reserve)
    }
}
