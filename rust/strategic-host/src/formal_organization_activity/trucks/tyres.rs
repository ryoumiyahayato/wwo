//! Separate tyre workshop at an operating chemical works. A paid normal
//! run records the larger load which the same dock and driver could handle.
//! It is not a reservation: each later trip reloads from physical stock.
use super::*;
#[path="tyres/learning.rs"]
mod learning;

const TOPIC:&str="synthetic_rubber";
// Simulation: 6,000 effective km of heavy service, checked at 56 dispatches.
// The old axle remains usable at the original rating after the pair expires.
const METRES:i64=6_000_000;
const CHECK:usize=56;

#[derive(Default,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Book{
    asks:BTreeMap<String,Offer>,
    orders:BTreeMap<String,Sign>,
    fitted:BTreeMap<String,Fit>,
    trials:BTreeMap<String,Offer>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    lessons:BTreeMap<String,Vec<learning::Comparison>>,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Fit{q:Offer,runs:Vec<Run>,signatures:BTreeMap<String,Sign>}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Offer{
    source:Run,works:String,shift:String,day:u32,synthetic:bool,first:bool,prior:Option<u32>,
    rate:i64,prices:Vec<i64>,
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Sign{day:i64,minute:i64,signer:String,buyer:String,works:String,center:String,synthetic:bool,first:bool,prior:Option<u32>,limit:i64}

impl Book{
    pub(super) fn active(&self,buyer:&str,day:u32)->bool{
        self.fitted.get(buyer).is_some_and(|f|f.q.day==day)
    }
    pub(super) fn empty(&self)->bool{
        self.asks.is_empty() && self.orders.is_empty() && self.fitted.is_empty() && self.trials.is_empty() && self.lessons.is_empty()
    }
    pub(super) fn receipts(&self)->impl Iterator<Item=String>+'_{
        let installed=self.fitted.values().map(|v|&v.q);
        self.asks.values().chain(self.trials.values()).chain(installed.clone())
            .flat_map(|q|[Some(q.shift.clone()),Some(q.source.batch()),Some(q.source.buyer_shift.clone()),
                q.prior.map(|d|format!("tyres:{}:{d}",q.source.buyer))].into_iter().flatten())
            .chain(installed.map(Offer::batch))
            .chain(self.lessons.values().flatten().flat_map(learning::Comparison::receipts))
            .chain(self.fitted.values().flat_map(|v|&v.runs).flat_map(|r|[r.batch(),r.buyer_shift.clone()]))
    }
    pub(super) fn record(&mut self,r:&Run){
        if r.axle.is_some(){self.fitted.get_mut(&r.buyer).unwrap().runs.push(r.clone());}
    }
}

impl Fit{
    fn used(&self)->i64{self.runs.iter().map(|r|2*r.metres).sum()}
    fn room(&self,metres:i64)->bool{self.runs.len()<CHECK && self.used()+2*metres<=METRES}
}

impl Offer{
    fn batch(&self)->String{format!("tyres:{}:{}",self.source.buyer,self.day)}
    fn hours(&self)->i64{8+8*i64::from(self.first)+8*i64::from(self.synthetic)}
    fn inputs(&self)->Vec<(&'static str,i64)>{
        // US 1945 S-6 is a ratio analogue for a game pair, not a German recipe.
        // 18 kg additional chemical feed -> 14 kg elastomer + 4 kg process waste.
        // 556 kWh full chain estimate: assume half upstream, charged in feed.
        let mut goods=vec![("natural_rubber",if self.synthetic{6}else{20}),
            ("industrial_chemicals",if self.synthetic{20}else{2}),("cotton_cloth",6),
            ("electricity_service",if self.synthetic{290}else{12}),
            ("machinery",if self.first{9}else{1})];
        if self.first{goods.push(("steel",75));}
        goods
    }
    fn total(&self)->Option<i64>{
        if self.prices.len()!=self.inputs().len() || self.prices.iter().any(|&p|p<=0) || self.rate<=0{return None;}
        self.prices.iter().try_fold(self.rate.checked_mul(self.hours()+i64::from(self.works!=self.source.buyer))?,
            |n,p|n.checked_add(*p)).filter(|n|*n<=MAX_AMOUNT)
    }
    fn key(&self)->String{
        format!("{}:{}:{}:{}:{}:{}:{}",self.batch(),self.works,self.source.batch(),self.synthetic,self.first,
            self.prior.unwrap_or_default(),self.total().unwrap())
    }
    fn bills(&self,market:&str,worker:&str,maker:&str)->Vec<(String,String,i64,&'static str,String)>{
        let id=self.batch();
        let mut bills=self.inputs().into_iter().zip(&self.prices).map(|((good,_),&n)|
            (format!("{id}:{good}"),market.into(),n,"goods",good.into())).collect::<Vec<_>>();
        bills.push((format!("{id}:wage"),worker.into(),self.rate*self.hours(),"wage",self.key()));
        if self.works!=self.source.buyer{bills.push((format!("{id}:order"),maker.into(),self.rate,"goods",id));}
        bills
    }
    fn signed(&self,s:&Sign)->bool{
        s.works==self.works && s.buyer==self.source.buyer && s.center==self.source.center && s.first==self.first
            && s.synthetic==self.synthetic && s.prior==self.prior && s.limit>=self.total().unwrap()
            && (1..=TERM).contains(&(i64::from(self.day)-s.day))
    }
}

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn rubber_record(&self,owner:&str,day:i64)->bool{
        self.activity.trucks.tyres.trials.get(owner)
            .is_some_and(|q|(0..=TERM).contains(&(day-i64::from(q.day))))
    }
    pub(super) fn tyre_choices(&self,f:&str,rows:&mut Vec<(String,String)>){
        let b=&self.activity.trucks.tyres;
        let Some(plant)=self.funded_site_base(f) else{return};
        let money=self.organization_currency(&plant.organization());
        if let Some(fit)=b.fitted.get(f){
            let material=if fit.q.synthetic{"混炼胎"}else{"天然胶胎"};
            rows.push((String::new(),format!("第{}日装{material}一对 · 重载折程{:.1}/6000公里 · {}/56趟到期 · 到期恢复2吨",
                fit.q.day,fit.used() as f64/1000.,fit.runs.len())));
        }
        if let Some(s)=b.orders.get(f){
            rows.push((format!("tyres:cancel:{f}"),format!("撤回轮胎单 · {} 向 {} · 上限{} · 至第{}日",
                s.buyer,s.works,money.amount(s.limit),s.day+TERM)));
            return;
        }
        if !self.truck_site(plant){return;}
        for q in b.asks.values().filter(|q|q.works==f || q.source.buyer==f){
            let Some(m)=self.funded_site_base(&q.works) else{continue};
            let Some(buyer)=self.funded_site_base(&q.source.buyer) else{continue};
            let formula=if q.synthetic{"缺天然胶 · 天然胶6千克、化学品20千克（18制14千克合成胶，损耗4）、290度电"}
                else{"天然胶20千克、化学品2千克、12度电"};
            let kit=if q.first{"改后轴钢75千克、机件9毫套"}else{"换胎机件1毫套"};
            let ready=!q.synthetic || self.technology_known_by(&m.organization(),TOPIC,self.clock.current_day());
            let action=if !ready{"待厂方研制"}else if f==q.source.buyer{"签装车"}else{"签供货"};
            let key=if ready{q.key()}else{String::new()};
            rows.push((key,format!("{action} · {}供{}后胎一对 · {formula}、棉布6千克、{kit}、{}工时 · 车主实付上限{}，有效28日 · 限载2.5吨，每趟多验1小时，耗油加两成",
                m.name,buyer.name,q.hours(),money.amount(q.total().unwrap()))));
            if q.synthetic{
                rows.push((String::new(),"1928年为游戏研究起点，高压班为准入条件。德国1936年试厂，路德维希港1943年量产。胶比类比美国1945年S-6。全链估556度，模型各半分摊，仅扣加工278度及制胎12度。".into()));
            }
        }
    }
    pub(super) fn order_tyres(&mut self,f:String,key:&str)->io::Result<()>{
        let b=&mut self.activity.trucks.tyres;
        if key.starts_with("tyres:cancel:"){b.orders.remove(&f);return Ok(());}
        let q=b.asks.values().find(|q|q.key()==key).ok_or_else(||invalid("轮胎报价已变"))?;
        b.orders.insert(f,Sign{day:self.clock.current_day(),minute:self.clock.snapshot().total_minutes,
            signer:self.player.clone(),buyer:q.source.buyer.clone(),works:q.works.clone(),
            center:q.source.center.clone(),synthetic:q.synthetic,first:q.first,prior:q.prior,limit:q.total().unwrap()});
        Ok(())
    }
    pub(super) fn tyre_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(TOPIC){return;}
        let Some(f)=self.organization(owner).and_then(|o|o.firm.as_deref()) else{return};
        let Some(p)=self.funded_site_base(f) else{return};
        let b=&self.activity.trucks.tyres;
        if let Some(s)=b.orders.get(f).filter(|s|s.works==f && s.synthetic){
            out.signed(TOPIC,s.day,&p.name,"供重载后胎一对");
        }
        for t in b.fitted.values().filter(|t|t.q.works==f && t.q.synthetic){
            out.installed(TOPIC,i64::from(t.q.day),&p.name,"混炼后胎实装一对");
            out.used(TOPIC,i64::from(t.q.day),&p.name,14,"千克合成胶制胎");
        }
    }
    pub(super) fn fit_tyres(&mut self,day:u32,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()>{
        let now=i64::from(day);
        if crate::calendar::date_at_day(now).0<1928{return Ok(());}
        let book=&mut self.activity.trucks.tyres;
        book.orders.retain(|_,s|now-s.day<=TERM);
        book.asks.retain(|_,q|now-i64::from(q.day)<=TERM);
        let requests=self.activity.trucks.fleet.values().filter_map(|v|v.latest.as_ref())
            .filter(|r|r.queued.is_some() && now-i64::from(r.day)<=TERM).cloned().collect::<Vec<_>>();
        if requests.is_empty(){return Ok(());}
        let mut plants=BTreeMap::<String,Vec<String>>::new();
        for (f,&n) in &self.enterprises.industry_daily_batches{
            if n<=0{continue;}
            let Some(p)=self.funded_site_base(f).filter(|p|p.recipe=="chemical_works") else{continue};
            if let Ok(c)=self.credit_center(p){plants.entry(c).or_default().push(f.clone());}
        }
        let mut busy=BTreeSet::new();
        for r in requests{
            let Some(firms)=plants.get(&r.center) else{continue};
            let Some(input)=local.get_mut(&r.center) else{continue};
            let orders=&self.activity.trucks.tyres.orders;
            let Some(q)=firms.iter().filter(|f|!busy.contains(*f))
                .filter_map(|f|self.quote_tyre(&r,self.funded_site_base(f)?,day,input))
                .filter(|q|[&q.works,&r.buyer].into_iter().all(|f|orders.get(f).is_none_or(|s|q.signed(s))))
                .min_by_key(|q|(!orders.contains_key(&q.works),
                    q.synthetic && !self.technology_known_by(&self.funded_site_base(&q.works).unwrap().organization(),TOPIC,now-1),
                    q.total().unwrap())) else{continue};
            let p=self.funded_site_base(&q.works).unwrap();
            let owner=p.organization();
            let buyer=self.funded_site_base(&r.buyer).unwrap();
            let account=self.ledger.default_account(&r.buyer).unwrap();
            let free=account.available-self.ledger.dividend_guard(account.account_id,&r.buyer);
            let ready=(!q.synthetic || self.technology_known_by(&owner,TOPIC,now-1))
                && [buyer,p].into_iter().all(|site|{
                    let f=site.firm();
                    let org=site.organization();
                    if self.player_directs(&org) || orders.contains_key(&f){
                        orders.get(&f).is_some_and(|s|q.signed(s) && s.signer==self.player
                            && s.minute<now*MINUTES_PER_DAY && self.player_alive() && self.player_directs(&org)
                            && self.finance.private_credit.active_operator(&org)==Some(org.as_str())
                            && self.truck_site(site))
                    }else{f!=r.buyer || q.total().unwrap()<=free/4}
                });
            if !ready{
                let study=q.synthetic && self.research_committed_from(&owner,TOPIC).is_none()
                    && !self.technology_known_by(&owner,TOPIC,now);
                if study {self.compare_tyre_shortage(&q);}
                let book=&mut self.activity.trucks.tyres;
                if study{book.trials.insert(owner,q.clone());}
                book.asks.insert(r.buyer.clone(),q);
                continue;
            }
            let signatures=[&q.works,&r.buyer].into_iter()
                .filter_map(|f|orders.get(f).map(|s|(f.clone(),s.clone()))).collect();
            let unit=p.polity.clone();
            let district=p.district_id;
            let payer=buyer.account();
            let market=self.macro_economy.markets()[&unit].id.clone();
            let bills=q.bills(&Ledger::market_account_id(&market),&self.ledger.opening_class_account(&r.center,0)?,&p.account());
            let legs=bills.iter().map(|(id,to,n,kind,reference)|PaymentLeg{
                id,from:&payer,to,amount:*n,kind,reference}).collect::<Vec<_>>();
            let ledger=&mut self.ledger;
            self.macro_economy.purchase_construction_inputs(&unit,&r.center,&q.inputs(),|prices|{
                if prices!=q.prices.as_slice(){return Err(invalid("轮胎批工料报价已变"));}
                ledger.with_market_seller(&market,|l|l.batch_payment(&q.batch(),&legs,now*MINUTES_PER_DAY,&BTreeMap::new()))
            })?;
            input.hours-=q.hours() as f64;
            *input.resources.district_budget(district).unwrap()-=q.hours() as f64;
            busy.insert(q.works.clone());
            let b=&mut self.activity.trucks;
            // One physical axle can fill only one supplier's quote. Release
            // competing offers on that same chassis, without paying them.
            b.tyres.orders.retain(|_,s|s.buyer!=r.buyer);
            b.tyres.asks.remove(&r.buyer);
            // A paid renewal may never change the fit on a signed dispatch.
            if b.offers.get(&r.buyer).is_some_and(|s|s.axle.is_some()){b.offers.remove(&r.buyer);}
            b.tyres.fitted.insert(r.buyer,Fit{q,runs:vec![],signatures});
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn rubber_study_site(&self,owner:&str,day:i64)->bool{
        let Some(q)=self.activity.trucks.tyres.trials.get(owner) else{return false};
        (0..=TERM).contains(&(day-i64::from(q.day))) && self.clear_haul(&q.source)
            && !self.ledger.disputed(&q.shift) && self.valid_tyre_quote(q)
            && self.funded_site_base(&q.works).is_some_and(|p|p.organization()==owner && self.truck_site(p)
                && self.credit_center(p).ok().as_ref()==Some(&q.source.center)
                && self.enterprises.lines.get(&q.works).and_then(|l|l.method_on(day)).is_some_and(|m|m.id=="chemical_works.haber"))
            && self.funded_site_base(&q.source.buyer).is_some_and(|b|self.truck_site(b)
                && self.credit_center(b).ok().as_ref()==Some(&q.source.center))
            && self.activity.trucks.tyres.asks.get(&q.source.buyer).is_some_and(|a|a.key()==q.key())
    }

    fn valid_tyre_quote(&self,q:&Offer)->bool{
        let Some(p)=self.funded_site_base(&q.works) else{return false};
        let r=&q.source;
        let Some(v)=self.activity.trucks.fleet.get(&r.buyer) else{return false};
        let d=i64::from(q.day);
        q.total().is_some() && d<=self.clock.current_day() && crate::calendar::date_at_day(d).0>=1928
            && q.first==q.prior.is_none()
            && q.prior.is_none_or(|prior|v.purchase.day<prior && prior<r.day
                && self.ledger.has_payment_batch(&format!("tyres:{}:{prior}",r.buyer)))
            && p.recipe=="chemical_works" && shift_present(&self.ledger,p,q.day,&q.shift)
            && self.macro_economy.local.get(&r.center).is_some_and(|n|n.unit==p.polity)
            && (!q.synthetic || q.shift==p.production_payment_reference(d*MINUTES_PER_DAY) && self.tyre_pressure(p,q.day))
            && (0..=TERM).contains(&(d-i64::from(r.day))) && r.queued.is_some()
            && v.purchase.day<r.day && r.center==v.purchase.center && v.latest.as_ref().is_some_and(|l|l.day>=r.day)
            && self.valid_truck_run(r,true)
    }

    fn valid_tyre_signer(&self,firm:&str,s:&Sign)->bool{
        (firm==s.works || firm==s.buyer) && (1..=MAX_AMOUNT).contains(&s.limit)
            && (0..=self.clock.snapshot().total_minutes).contains(&s.minute)
            && s.day==s.minute/MINUTES_PER_DAY && self.person(&s.signer).is_some()
    }

    fn archive_tyre_payment(&self,q:&Offer)->bool{
        if !self.valid_tyre_quote(q) || !self.ledger.has_payment_batch(&q.batch()){return false;}
        let r=&q.source;
        let Some(p)=self.funded_site_base(&q.works) else{return false};
        let Some(b)=self.funded_site_base(&r.buyer) else{return false};
        let day=i64::from(q.day);
        if q.synthetic && !self.technology_known_by(&p.organization(),TOPIC,day-1){return false;}
        let market=Ledger::market_account_id(&self.macro_economy.markets()[&p.polity].id);
        let Ok(worker)=self.ledger.opening_class_account(&r.center,0) else{return false};
        if q.bills(&market,&worker,&p.account()).iter().any(|(id,to,n,kind,reference)|
            self.ledger.payment_minute(id)!=Some(day*MINUTES_PER_DAY)
            || !self.ledger.has_payment(id,&b.account(),to,*n,kind,reference)){return false;}
        true
    }
    fn valid_fitting_pair(&self,f:&Fit)->bool{
        let q=&f.q;
        if !self.archive_tyre_payment(q) || f.runs.len()>CHECK{return false;}
        if f.signatures.iter().any(|(firm,s)|!self.valid_tyre_signer(firm,s) || !q.signed(s)){return false;}
        let r=&q.source;
        let mut prior=q.day;
        let latest=self.activity.trucks.fleet[&r.buyer].latest.as_ref().unwrap();
        for run in &f.runs{
            if run.buyer!=r.buyer || run.center!=r.center || run.axle!=Some(q.day) || run.day<=prior
                || run.day>latest.day || !self.valid_truck_run(run,true){return false;}
            prior=run.day;
        }
        f.used()<=METRES && (latest.axle!=Some(q.day) || prior==latest.day)
    }

    pub(super) fn validate_tyres(&self)->io::Result<()>{
        let b=&self.activity.trucks.tyres;
        let mut shifts=BTreeSet::new();
        if b.fitted.iter().any(|(buyer,f)|&f.q.source.buyer!=buyer || !shifts.insert((&f.q.works,f.q.day)) || !self.valid_fitting_pair(f))
            || b.asks.iter().any(|(buyer,q)|&q.source.buyer!=buyer || !self.valid_tyre_quote(q)
                || q.prior!=b.fitted.get(buyer).map(|f|f.q.day))
            || b.orders.iter().any(|(firm,s)|!self.valid_tyre_signer(firm,s)
                || s.first!=s.prior.is_none() || s.prior!=b.fitted.get(&s.buyer).map(|f|f.q.day)
                || self.activity.trucks.fleet.get(&s.buyer).is_none_or(|v|s.center!=v.purchase.center)
                || self.funded_site_base(&s.works).is_none_or(|p|p.recipe!="chemical_works"))
            || b.trials.iter().any(|(owner,q)|!q.synthetic || !self.valid_tyre_quote(q)
                || self.funded_site_base(&q.works).is_none_or(|p|p.organization()!=*owner)){
            return Err(invalid("重载厂车、轮胎验收或化工班与原始收据不符"));
        }
        self.validate_tyre_lessons()?;
        self.validate_rubber_payments()
    }
    pub(super) fn valid_axle_load(&self,r:&Run)->bool{
        if self.macro_economy.axle_grams(&r.good,r.milli,r.axle.is_some()).is_none(){return false;}
        if let Some(n)=r.queued{
            if r.build.is_some() || r.axle.is_some() || n<=r.milli || self.macro_economy.axle_grams(&r.good,n,true).is_none(){return false;}
        }
        r.axle.is_none_or(|d|d<r.day && r.build.is_none() && self.ledger.has_payment_batch(&format!("tyres:{}:{d}",r.buyer)))
    }

    pub(super) fn fitted_day(&self,firm:&str,day:u32,metres:i64)->Option<u32>{
        let b=&self.activity.trucks;
        let fit=b.tyres.fitted.get(firm)?;
        let d=fit.q.day;
        if day<=d || !fit.room(metres) || b.signed.get(firm).is_some_and(|s|s.axle!=Some(d))
            || !self.clear_tyre(&fit.q){return None;}
        Some(d)
    }

    fn clear_tyre(&self,q:&Offer)->bool{
        let id=q.batch();
        !self.ledger.disputed(&q.shift) && !self.ledger.disputed(&format!("{id}:wage"))
            && !self.ledger.disputed(&format!("{id}:order"))
            && q.inputs().iter().all(|(g,_)|!self.ledger.disputed(&format!("{id}:{g}")))
    }

    fn tyre_pressure(&self,p:&IndustrialPlant,day:u32)->bool{
        let d=i64::from(day);
        self.technology_known_by(&p.organization(),"high_pressure_catalysis",d-1)
            && self.technology_known_by(&p.organization(),"synthetic_nitrogen",d-1)
            && self.enterprises.lines.get(&p.firm()).and_then(|l|l.method_on(d))
                .is_some_and(|m|m.id=="chemical_works.haber")
    }

    fn clear_haul(&self,r:&Run)->bool{
        !self.ledger.disputed(&r.buyer_shift) && !self.ledger.disputed(&format!("{}:driver",r.batch()))
            && !self.ledger.disputed(&format!("{}:oil",r.batch())) && self.valid_truck_run(r,true)
    }

    fn quote_tyre(&self,r:&Run,p:&IndustrialPlant,day:u32,input:&mut LocalInputs)->Option<Offer>{
        let buyer=self.funded_site_base(&r.buyer)?;
        let center=&r.center;
        let d=i64::from(day);
        if p.recipe!="chemical_works" || !self.truck_site(buyer) || p.polity!=buyer.polity
            || self.credit_center(p).ok()?.as_str()!=center || self.credit_center(buyer).ok()?.as_str()!=center
            || r.queued.is_none() || !(0..=TERM).contains(&(d-i64::from(r.day))) || !self.clear_haul(r){return None;}
        let fitted=self.activity.trucks.tyres.fitted.get(&r.buyer);
        if self.activity.trucks.signed.get(&r.buyer).is_some_and(|s|s.axle.is_some()){return None;}
        if fitted.is_some_and(|f|f.room(r.metres) || f.q.day>=r.day || !self.clear_tyre(&f.q)){return None;}
        let shift=self.truck_shift(p,day)?;
        if self.ledger.disputed(&shift){return None;}
        let e=&self.macro_economy;
        let node=e.local.get(center)?;
        let price=|g,n|e.construction_input_quote(&p.polity,center,g,n).ok();
        let synthetic=price("natural_rubber",20).is_none();
        if synthetic && (!self.tyre_pressure(p,day) || shift!=p.production_payment_reference(d*MINUTES_PER_DAY)){return None;}
        let mut q=Offer{source:r.clone(),works:p.firm(),shift,day,first:fitted.is_none(),prior:fitted.map(|v|v.q.day),synthetic,
            rate:node.paid_sector_work(d*MINUTES_PER_DAY)[1].0?,prices:Vec::new()};
        if !e.yard_trial_hours(center,input,p.district_id,q.hours()){return None;}
        q.prices=q.inputs().into_iter().map(|(g,n)|price(g,n)).collect::<Option<Vec<_>>>()?;
        let total=q.total()?;
        let market=Ledger::market_account_id(&e.markets()[&p.polity].id);
        let cost=q.prices.iter().sum::<i64>();
        let worker=self.ledger.opening_class_account(center,0).ok()?;
        let account=self.ledger.default_account(&r.buyer)?;
        if total>account.available-self.ledger.dividend_guard(account.account_id,&r.buyer)
            || node.receipts_due>MAX_AMOUNT-cost || self.ledger.room_for_receipt(&market).unwrap_or(MAX_AMOUNT)<cost
            || self.ledger.room_for_receipt(&worker)?<q.rate*q.hours()
            || q.works!=r.buyer && self.ledger.room_for_receipt(&p.account())?<q.rate
            || self.ledger.has_payment_batch(&q.batch()){return None;}
        Some(q)
    }
}
