//! Finish one accepted 3.5 kg blank. A separate 3.5 kg wheel is dressed from
//! today's paid machine-shop lot and exhausted on that job. Grinding removes
//! 0.5 kg. Neither abrasive nor swarf goes back into public stocks.
use super::*;
#[path="grinding/copying.rs"]
mod copying;
#[path="grinding/rail.rs"]
mod rail;
use copying::COPY;

const TECH:&str="precision_grinders";
const POWER:(&str,i64)=("electricity_service",10);
const HOURS:i64=3;
const INTERVAL:i64=33; // Four intervals cover the 130 day bearing trial.

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Grinding {
    samples:BTreeMap<String,Vec<Order>>,
    signed:BTreeMap<String,Ticket>,
    stock:BTreeMap<String,Piece>,
    #[serde(skip_serializing_if="copying::Copies::empty")]
    copies:copying::Copies,
    #[serde(skip_serializing_if="rail::RailOrders::empty")]
    rail:rail::RailOrders,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Ticket {day:i64,source:String,cap:i64,#[serde(default)] profile:Option<(String,i64)>}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Piece {
    order:Order, output:String, day:i64, rate:i64, power:i64, wheel:i64,
    fitted:Option<(i64,i64,i64)>, // day, number of lines and original steel bill
    #[serde(default,skip_serializing_if="Option::is_none")]
    trace:Option<copying::Trace>,
}
impl Piece {
    fn id(&self)->String{format!("grind:{}:{}:{}",self.order.key(),self.order.used,self.day)}
    fn cost(&self)->Option<i64>{
        self.rate.checked_mul(self.hours()+self.count())?.checked_add(self.power)?.checked_add(self.wheel)?.checked_add(self.plate())
    }
    fn bills(&self,market:&str,worker:&str,maker:&str)->Vec<(String,String,i64,&'static str,String)>{
        let k=self.id();
        let mut v=vec![(format!("{k}:electric"),market.into(),self.power,"goods",POWER.0.into()),
         (format!("{k}:wheel"),market.into(),self.wheel,"goods","machinery".into()),
         (format!("{k}:hours"),worker.into(),self.hours()*self.rate,"wage",self.order.center.clone()),
         (format!("{k}:finish"),maker.into(),self.rate*self.count(),"goods","machinery".into())];
        if self.plate()>0{v.push((format!("{k}:plate"),market.into(),self.plate(),"goods","steel".into()));}
        v
    }
}
impl Grinding {
    pub(super) fn empty(&self)->bool{self.samples.is_empty() && self.signed.is_empty() && self.stock.is_empty() && self.copies.empty() && self.rail.empty()}
    pub(super) fn mastered(&self,owner:&str,id:&str,day:i64)->bool{
        id==TECH && self.samples.get(owner).is_some_and(|v|v.len()==STUDIES && v[STUDIES-1].closed<=day)
            || id==TECH && self.rail.known(owner,day)
            || self.copies.known(owner,id,day)
    }
    pub(super) fn orders(&self)->impl Iterator<Item=&Order>{
        self.samples.values().flatten().chain(self.stock.values().chain(self.copies.records()).chain(self.rail.records()).map(|s|&s.order))
    }
    pub(super) fn receipts(&self)->impl Iterator<Item=String>+'_{
        self.stock.values().chain(self.copies.records()).chain(self.rail.records()).flat_map(|p|{
            let mut v=vec![p.id(),p.output.clone()];
            v.extend(p.bills("","","").into_iter().map(|row|row.0));
            if let Some((day,_,_))=p.fitted{
                v.push(format!("upkeep:{}:{day}:steel",p.order.buyer));
            }
            if let Some((day,_,_))=p.trace.as_ref().and_then(|t|t.second){
                v.push(format!("upkeep:{}:{day}:steel",p.order.buyer));
            }
            v
        })
    }
}
impl Book {
    pub(in crate::formal_bootstrap) fn bearing_credit(&self,ledger:&Ledger,firm:&str,center:&str,day:i64)->i64{
        let Some(p)=self.grinding.stock.get(firm) else{return 0};
        if p.left()==0 || p.day>=day || p.order.center!=center || !clear_order(ledger,&p.order)
            || !ledger.has_payment_batch(&p.id()) || ledger.disputed(&p.id()) || ledger.disputed(&p.output)
            || p.bills("","","").iter().any(|(id,_,n,_,_)|ledger.disputed(id)
                || ledger.payment(id).is_none_or(|v|v.amount!=*n)){return 0;}
        3*p.left()
    }
    pub(in crate::formal_bootstrap) fn fit_bearing(&mut self,firm:&str,day:i64,n:i64,amount:i64){
        let p=self.grinding.stock.get_mut(firm).unwrap();
        let prior=p.fitted.is_some();
        p.fitted.get_or_insert((day,n,amount));
        if let Some(t)=p.trace.as_mut().filter(|_|prior || n>=2){t.second=Some((day,n,amount));}
    }
}

fn clear_order(ledger:&Ledger,o:&Order)->bool{
    let sale=o.key_sale();
    o.price>0 && !ledger.disputed(&sale) && ledger.payment(&sale).is_some_and(|r|r.amount==o.price)
        && o.cases.iter().enumerate().all(|(n,c)|!ledger.disputed(&o.key_pack(n))
            && !ledger.disputed(&c.output) && !ledger.disputed(&c.shift))
        && (0..o.checks.len()).all(|n|!ledger.disputed(&o.key_check(n)))
}
impl InitialWorld {
    pub(super) fn grinder_choices(&self,f:&str,day:i64,rows:&mut Vec<(String,String)>){
        self.copy_details(f,rows);
        let book=&self.technology_v2.spares;
        let g=&book.grinding;
        for p in g.stock.values().filter(|p|p.order.buyer==f || p.order.maker==f){
            if let Some(t)=&p.trace{
                let money=self.organization_currency(&self.funded_site_base(f).unwrap().organization());
                rows.push((String::new(),format!("{} · 第{}日仿形两件 · 余{}件 · 第{}日样板 · 较同日两次单件加工省{}",t.model,p.day,p.left(),t.setup,money.amount(t.singles-p.cost().unwrap()))));
                continue;
            }
            let state=p.fitted.map_or_else(||"机车厂待修库存".into(),|(d,n,_)|format!("第{d}日检修{n}条线，合计少领钢3公斤"));
            rows.push((String::new(),format!("第{}日精磨一件 · 装用3公斤，磨屑0.5公斤 · {state}",p.day)));
        }
        if let Some(t)=g.signed.get(f){
            rows.push((format!("grind:off:{}",t.day),format!("撤回精磨委托 · 第{}日到期",t.day+TERM)));
            return;
        }
        for o in book.orders.values().filter(|o|o.buyer==f || o.maker==f){
            if !self.grinder_pair(o,day+1){continue;}
            let b=self.funded_site_base(&o.buyer).unwrap();
            let m=self.funded_site_base(&o.maker).unwrap();
            let buyer=o.buyer==f;
            let cap=if buyer{self.spare_cash(f)/10}else{MAX_AMOUNT};
            if cap<=0{continue;}
            if let Some((model,setup))=self.profile_offer(o,day+1){
                let detail=if setup==0{"新制样板另加1公斤钢、1工时"}else{"沿用已付样板"};
                let peer=if buyer{&m.name}else{&b.name};
                let price=if buyer{format!("买方支出上限{}",self.organization_currency(&b.organization()).amount(cap))}else{"收两工时加工费".into()};
                rows.push((format!("grind:copy:{cap}:{}",o.key()),format!("{peer} · {model}仿形两件 · 28日内一次 · 两坯、两磨具、20毫单位电、4工时及两份加工费，{detail} · {price} · 不转单件")));
            }
            let action=if buyer{
                format!("委托{}用已付款备件一件作坯，另付上限{}",m.name,self.organization_currency(&b.organization()).amount(cap))
            }else{format!("向{}提供一班加工，收一工时加工费",b.name)};
            rows.push((format!("grind:{cap}:{}",o.key()),format!("{action} · 28日内一次 · 客户付一毫套磨具、10毫单位电及3工时，另付加工费 · 缺项不扣，原修照旧")));
        }
    }
    pub(super) fn sign_grinder(&mut self,owner:&str,key:&str)->io::Result<()>{
        let f=self.organization(owner).unwrap().firm.clone().unwrap();
        let day=self.clock.current_day();
        if key.starts_with("grind:off:"){self.technology_v2.spares.grinding.signed.remove(&f);return Ok(());}
        let tail=&key["grind:".len()..];
        let (cap,source)=tail.strip_prefix("copy:").unwrap_or(tail).split_once(':').ok_or_else(||invalid("精磨委托缺单"))?;
        let profile=if tail.starts_with("copy:"){
            Some(self.technology_v2.spares.orders.values().find(|o|o.key()==source)
                .and_then(|o|self.profile_offer(o,day+1)).ok_or_else(||invalid("仿形委托缺样板"))?)
        }else{None};
        self.technology_v2.spares.grinding.signed.insert(f,Ticket{day,cap:cap.parse().map_err(|_|invalid("精磨金额错误"))?,source:source.into(),profile});
        Ok(())
    }
    pub(super) fn grinder_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(TECH){return;}
        let Some(f)=self.organization(owner).and_then(|o|o.firm.as_deref()) else{return};
        let s=&self.technology_v2.spares.grinding;
        if let Some(p)=s.signed.get(f){
            if let Some(m)=self.funded_site_base(f).filter(|m|m.recipe=="machine_works"){
                out.signed(TECH,p.day,&m.name,"备件高速轴承精磨");
                if p.profile.is_some() && out.has(COPY){out.signed(COPY,p.day,&m.name,"双件仿形待加工");}
            }
        }
        for p in s.stock.values().filter(|p|p.order.maker==f){
            if let Some(m)=self.funded_site_base(f){
                out.used(TECH,p.day,&m.name,p.count(),"件已交");
                if p.trace.is_some() && out.has(COPY){out.used(COPY,p.day,&m.name,2,"件仿形交割");}
            }
        }
    }
    pub(super) fn validate_grinding<'a>(&'a self,trucks:&BTreeSet<(Option<&str>,u32)>,
        slots:&mut BTreeMap<(&'a str,i64),String>)->io::Result<()>{
        let day=self.clock.current_day();
        let b=&self.technology_v2.spares;
        let g=&b.grinding;
        for (f,t) in &g.signed{
            if self.funded_site_base(f).is_none() || !(1..=day).contains(&t.day) || day-t.day>TERM ||
                !b.orders.values().any(|o|(&o.maker==f || &o.buyer==f) && o.key()==t.source && o.closed<=t.day
                    && self.gauge_customer(o).is_some_and(|m|self.technology_known_by(&m,TECH,t.day)
                        && t.profile.as_ref().is_none_or(|(model,setup)|!model.is_empty() && (0..=t.day).contains(setup)
                            && self.technology_known_by(&m,COPY,t.day))))
                || !(1..=MAX_AMOUNT).contains(&t.cap){return Err(invalid("精磨授权不符"));}
        }
        for (owner,rows) in &g.samples{
            if rows.is_empty() || rows.len()>STUDIES || rows.windows(2).any(|v|v[1].closed-v[0].closed<INTERVAL)
                || rows.iter().any(|o|self.gauge_customer(o).as_ref()!=Some(owner) || o.used!=0
                    || self.research_committed_from(owner,TECH).is_some_and(|d|d<o.closed)){
                return Err(invalid("精磨实收样本不符"));
            }
        }
        for (f,p) in g.stock.iter().chain(g.copies.records().chain(g.rail.records()).map(|p|(&p.order.buyer,p))){
            let o=&p.order;
            let m=self.funded_site_base(&o.maker).unwrap();
            let buyer=self.funded_site_base(f).ok_or_else(||invalid("精磨客户不存在"))?;
            let minute=p.day.checked_mul(MINUTES_PER_DAY).ok_or_else(||invalid("精磨日期越界"))?;
            if f!=&o.buyer || p.day<=o.closed || p.day>day || o.last>p.day || o.remaining()<=0
                || self.gauge_customer(o).is_none() || !self.technology_known_by(&m.organization(),TECH,p.day-1)
                || b.orders.get(f).is_none_or(|now|now.key()==o.key() && (now.used<o.used+p.count() || now.last<p.day)
                    || now.key()!=o.key() && now.opened<=p.day)
                || self.enterprises.lines.get(&o.maker).and_then(|l|l.method_on(p.day)).is_none_or(|pm|pm.id!=PM)
                || !shift_present(&self.ledger,m,p.day as u32,&p.output)
                || trucks.contains(&(Some(o.maker.as_str()),p.day as u32))
                || slots.insert((&o.maker,p.day),p.id()).is_some_and(|k|k!=p.id())
                || !(1..=MAX_AMOUNT/32).contains(&p.rate) || p.power<=0 || p.wheel<=0
                || p.cost().is_none_or(|n|n>MAX_AMOUNT) || !self.ledger.has_payment_batch(&p.id()){
                return Err(invalid("精磨毛坯或当班磨具重复"));
            }
            let market=Ledger::market_account_id(&self.macro_economy.markets()[&buyer.polity].id);
            let worker=self.ledger.opening_class_account(&o.center,0)?;
            let payer=buyer.account();
            if p.bills(&market,&worker,&m.account()).iter().any(|(id,to,n,kind,r)|
                self.ledger.payment_minute(id)!=Some(minute) || !self.ledger.has_payment(id,&payer,to,*n,kind,r)){
                return Err(invalid("精磨实购不符"));
            }
            if let Some((d,n,amount))=p.fitted{
                let id=format!("upkeep:{f}:{d}:steel");
                if d<=p.day || d>day || n<1 || amount<=0 || self.ledger.payment_minute(&id)!=Some(d*MINUTES_PER_DAY)
                    || !self.ledger.has_payment(&id,&payer,&market,amount,"goods","steel"){
                    return Err(invalid("精磨件装用凭证不符"));
                }
            }
        }
        self.validate_copying()?;
        self.validate_rail_grinding()
    }
    fn grinder_pair(&self,o:&Order,day:i64)->bool{
        let Some(m)=self.funded_site_base(&o.maker) else{return false};
        let Some(b)=self.funded_site_base(&o.buyer) else{return false};
        let s=&self.technology_v2.spares.grinding;
        o.closed<day && o.remaining()>0 && clear_order(&self.ledger,o) && self.gauge_customer(o).is_some()
            && self.technology_known_by(&m.organization(),TECH,day-1) && self.spare_pair(b,m,&o.center)
            && !self.org_registry.allocation.stopped(&b.organization(),"upkeep")
            && s.stock.get(&o.buyer).is_none_or(|p|p.left()==0 && p.order.key()!=o.key())
    }

    fn grinder_quote(&self,o:&Order,day:i64,input:&mut LocalInputs)->Option<Piece>{
        if !self.grinder_pair(o,day){return None;}
        let b=self.funded_site_base(&o.buyer)?;
        let m=self.funded_site_base(&o.maker)?;
        if m.firm()!=o.maker || self.credit_center(m).ok()?!=o.center{return None;}
        let wear=self.enterprises.industry_wear.get(&o.buyer)?;
        let node=self.macro_economy.local.get(&o.center)?;
        let day_min=day*MINUTES_PER_DAY;
        let mut cap=self.spare_cash(&o.buyer);
        let mut signed=None;
        for p in [b,m]{
            if self.player_directs(&p.organization()){
                let ticket=self.technology_v2.spares.grinding.signed.get(&p.firm())?;
                if ticket.source!=o.key() || !(1..=TERM).contains(&(day-ticket.day)){return None;}
                if signed.is_some_and(|v|v!=ticket.profile.is_some()){return None;}
                signed=Some(ticket.profile.is_some());
                if ticket.profile.is_some() && ticket.profile!=self.profile_offer(o,day){return None;}
                cap=cap.min(ticket.cap);
            }
        }
        let manual=self.player_directs(&b.organization());
        if !manual {
            let steel=node.goods["steel"].inventory.min(self.macro_economy.markets()[&b.polity].commodities["steel"].inventory);
            if wear.overdue_lines==0 && wear.operating_days<SERVICE_DAYS-7
                || steel*1000.>=10.*wear.overdue_lines.max(b.daily_capacity) as f64{return None;}
            cap/=10;
        }
        if self.enterprises.industry_daily_batches.get(&o.maker).copied().unwrap_or(0)<1
            || self.macro_economy.spare_output(&o.center)<1
            || self.macro_economy.spare_hours(&o.center,input.hours).min(*input.resources.district_budget(b.district_id)?)<HOURS as f64{return None;}
        let output=[m.production_payment_reference(day_min),format!("private-wage:{}:{day_min}",m.site())]
            .into_iter().find(|key|!self.ledger.disputed(key) && shift_present(&self.ledger,m,day as u32,key))?;
        let power=self.macro_economy.construction_input_quote(&b.polity,&o.center,POWER.0,POWER.1).ok()?;
        let wheel=self.macro_economy.factory_service_budget_quote(&o.center,&[("machinery",1)])?;
        let rate=node.paid_sector_work(day_min)[1].0.filter(|n|(1..=MAX_AMOUNT/32).contains(n))?;
        let piece=Piece{order:o.clone(),day,output,rate,power,wheel,fitted:None,trace:None};
        let market=Ledger::market_account_id(&self.macro_economy.markets()[&b.polity].id);
        let worker=self.ledger.opening_class_account(&o.center,0).ok()?;
        if power<=0 || wheel<=0 || self.ledger.has_payment_batch(&piece.id()) || self.ledger.retired_order(&piece.id()){return None;}
        let hours=self.macro_economy.spare_hours(&o.center,input.hours).min(*input.resources.district_budget(b.district_id)?);
        let can_pay=|p:&Piece|{
            let Some(cost)=p.cost().filter(|n|*n<=cap) else{return false};
            let inputs=cost-rate*(p.hours()+p.count());
            hours>=p.hours() as f64 && self.macro_economy.spare_output(&o.center)>=p.count()
                && self.ledger.room_for_receipt(&worker).unwrap_or(0)>=rate*p.hours()
                && self.ledger.room_for_receipt(&m.account()).unwrap_or(0)>=rate*p.count()
                && node.receipts_due<=MAX_AMOUNT-inputs
                && self.ledger.room_for_receipt(&market).unwrap_or(MAX_AMOUNT)>=inputs
        };
        if signed!=Some(false){
            if let Some(pair)=self.copying_quote(&piece,day).filter(&can_pay){return Some(pair);}
            if signed==Some(true){return None;}
        }
        can_pay(&piece).then_some(piece)
    }

    pub(super) fn grind_spares(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>,busy:&mut BTreeSet<String>)->io::Result<()>{
        self.compare_profiles(day);
        let book=&mut self.technology_v2.spares;
        book.grinding.signed.retain(|f,s|day-s.day<=TERM && book.orders.values().any(|o|
            (&o.buyer==f || &o.maker==f) && o.key()==s.source && o.remaining()>0));
        if crate::calendar::date_at_day(day-1).0<1935{return Ok(());}
        let mut jobs=Vec::new();
        for o in self.technology_v2.spares.orders.values(){
            if o.price>0 && !busy.contains(&o.maker) && o.second.is_none(){jobs.push(o.buyer.clone());}
        }
        for k in jobs {
            let o=&self.technology_v2.spares.orders[&k];
            if busy.contains(&o.maker){continue;}
            let Some(input)=local.get_mut(&o.center) else{continue};
            let Some(p)=self.grinder_quote(o,day,input) else{continue};
            let b=self.funded_site_base(&k).unwrap();
            let maker=self.funded_site_base(&o.maker).unwrap().account();
            let (unit,district,payer)=(b.polity.clone(),b.district_id,b.account());
            let worker=self.ledger.opening_class_account(&o.center,0)?;
            let market=self.macro_economy.markets()[&unit].id.clone();
            let bills=p.bills(&Ledger::market_account_id(&market),&worker,&maker);
            let legs:Vec<_>=bills.iter().map(|(id,to,n,kind,r)|PaymentLeg{
                id,from:&payer,to,amount:*n,kind,reference:r}).collect();
            let ledger=&mut self.ledger;
            self.macro_economy.purchase_construction_inputs(&unit,&o.center,&p.inputs(),|prices|{
                if prices[0]!=p.power || prices.get(1).copied().unwrap_or(0)!=p.plate(){return Err(invalid("精磨用电或制样钢价格变化"));}
                ledger.with_market_seller(&market,|l|l.batch_payment(&p.id(),&legs,day*MINUTES_PER_DAY,&BTreeMap::new()))
            })?;
            self.macro_economy.seal_spares(&o.center,&o.maker,p.count());
            self.macro_economy.deliver_spares(&o.center,p.count(),p.wheel);
            *input.resources.district_budget(district).unwrap()-=p.hours() as f64;
            input.hours-=p.hours() as f64;
            busy.insert(o.maker.clone());
            let book=&mut self.technology_v2.spares;
            let current=book.orders.get_mut(&k).unwrap();
            current.used+=p.count();
            current.last=day;
            book.grinding.signed.remove(&k);
            if book.grinding.signed.get(&current.maker).is_some_and(|t|t.source==current.key()){
                book.grinding.signed.remove(&current.maker);
            }
            book.grinding.copies.remember(&p);
            book.grinding.stock.insert(k,p);
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn grinder_customer_order(&self,owner:&str)->bool{
        if self.clock.current_date().year<1935{return false;}
        let Some(mill)=self.organization(owner).and_then(|org|org.firm.as_deref()).and_then(|f|self.funded_site_base(f))
            .filter(|m|m.recipe=="machine_works" && m.organization()==owner) else{return false};
        self.technology_v2.spares.orders.values().any(|o|o.maker==mill.firm() && o.price>0 && o.second.is_none()
            && self.funded_site_base(&o.buyer).is_some_and(|b|b.recipe=="railway_works" && self.spare_pair(b,mill,&o.center)))
    }
    fn gauge_customer(&self,o:&Order)->Option<String>{
        if o.price<=0 || o.second.is_some() || o.cases.len()!=CASES || o.cases.iter().any(|c|c.qty!=o.target)
            || crate::calendar::date_at_day(o.opened-1).0<1935
            || self.funded_site_base(&o.buyer)?.recipe!="railway_works"{return None;}
        let owner=self.funded_site_base(&o.maker)?.organization();
        ["abrasive_wheels","gauge_blocks","self_aligning_bearings"].into_iter()
            .all(|s|self.technology_known_by(&owner,s,o.opened-1)).then_some(owner)
    }
    pub(super) fn record_grinding(&mut self,o:&Order){
        let Some(owner)=self.gauge_customer(o) else{return};
        if self.research_committed_from(&owner,TECH).is_some() || self.technology_known_by(&owner,TECH,o.closed-1){return;}
        let v=self.technology_v2.spares.grinding.samples.entry(owner).or_default();
        if v.len()<STUDIES && v.last().is_none_or(|p|o.closed-p.closed>=INTERVAL){v.push(o.clone());}
    }
    pub(in crate::formal_bootstrap) fn grinder_record(&self,owner:&str,day:i64)->bool{
        if self.rail_grinder_record(owner,day){return true;}
        self.technology_v2.spares.grinding.samples.get(owner).and_then(|v|v.first()).is_some_and(|o|o.closed<=day)
    }
    pub(in crate::formal_bootstrap) fn grinder_site(&self,owner:&str)->bool{
        if self.rail_grinder_site(owner){return true;}
        self.technology_v2.spares.grinding.samples.get(owner).into_iter().flatten().any(|o|{
            self.funded_site_base(&o.buyer).zip(self.funded_site_base(&o.maker))
                .is_some_and(|(b,m)|m.organization()==owner && self.spare_pair(b,m,&o.center))
        })
    }
    pub(in crate::formal_bootstrap) fn grinding_evidence(&self,owner:&str)
        ->Option<(&'static str,usize,u32,(&'static str,&'static str))>{
        let Some(v)=self.technology_v2.spares.grinding.samples.get(owner) else{return self.rail_grinder_evidence(owner)};
        Some((TECH,v.len(),v.last()?.closed as u32,("机车厂足量验收的本厂量规备件","单")))
    }
    pub(in crate::formal_bootstrap) fn pending_grinding(&self,owner:&str,id:&str,day:i64)->bool{
        id==TECH && self.grinding_evidence(owner).is_some_and(|(_,n,d,_)|n==STUDIES-1 && day-i64::from(d)<=INTERVAL+TERM)
    }
}
