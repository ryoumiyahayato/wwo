//! Four separate machine-shop deliveries for a named customer's working stock.
//! Sealed goods remain market property until the inspection order closes.
use super::*;
use crate::formal_bootstrap::technology_v2::tariff_shift_present as shift_present;
use std::collections::BTreeSet;

const TOPIC:&str="acceptance_sampling";
const SUBJECT:&str="statistical_process_control";
const PM:&str="machine_works.inspected";
const TERM:i64=28;
const CASES:usize=4;
const STUDIES:usize=5;

#[derive(Clone,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Stamp {day:i64, rate:i64}

#[derive(Clone,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Case {day:i64,qty:i64,rate:i64,output:String,shift:String}

#[derive(Clone,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Order {
    buyer:String, maker:String, center:String, opened:i64, target:i64, sampled:bool,
    cases:Vec<Case>, checks:Vec<Stamp>, closed:i64, price:i64, used:i64, last:i64,
}

impl Order {
    fn key(&self)->String {
        format!("spares:{}:{}:{}:{}:{}",self.buyer,self.maker,self.opened,self.target,u8::from(self.sampled))
    }
    fn qty(&self)->i64 {self.cases.iter().map(|c|c.qty).sum()}
    fn paid(&self)->i64 {self.cases.iter().map(|c|c.rate).chain(self.checks.iter().map(|c|2*c.rate)).sum()}
    fn index(&self,n:usize)->usize {if self.sampled && n>0 {CASES-1} else {n}}
    fn count(&self)->usize {if self.sampled {2} else {CASES}}
    // One 3.5 kg part of packing tolerance, and only for a case of at
    // least twenty. A shortage never creates credit for an absent part.
    fn short(&self,n:usize)->bool {
        self.target-self.cases[n].qty>i64::from(self.target>=20)
    }
    fn failed(&self)->bool {(0..self.checks.len()).any(|n|self.short(self.index(n)))}
    fn expired(&self,day:i64)->bool {day-self.opened>=TERM}
    fn key_pack(&self,i:usize)->String {format!("{}:case:{i}:{}",self.key(),self.cases[i].qty)}
    fn key_check(&self,i:usize)->String {format!("{}:weigh:{}",self.key(),self.index(i))}
    fn key_sale(&self)->String {format!("{}:accepted:{}",self.key(),self.qty())}
}

#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Permit {peer:String,day:i64,limit:i64,buy:bool}

#[derive(Default,Deserialize,Serialize)]
#[serde(default,deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct Book {
    signed:BTreeMap<String,Permit>,
    orders:BTreeMap<String,Order>,
    // Each accepted observation retains the four dispatches and the
    // buyer's checks, even after the parts have been consumed.
    observations:BTreeMap<String,Vec<Order>>,
    examples:BTreeMap<String,Order>,
    #[serde(skip)]
    requests:BTreeMap<String,i64>,
}

impl Book {
    pub(in crate::formal_bootstrap) fn empty(&self)->bool {
        self.signed.is_empty() && self.orders.is_empty() && self.observations.is_empty() && self.examples.is_empty()
    }
    pub(in crate::formal_bootstrap) fn issue(&mut self,firm:&str,owner:&str,day:i64,parts:&mut i64) {
        if *parts<=0 || firm.strip_prefix("firm:").is_none_or(|name|Some(name)!=owner.strip_prefix("organization:")) {return;}
        if let Some(o)=self.orders.get_mut(firm).filter(|o|o.price>0 && o.closed<day && o.last<day) {
            let take=(*parts).min(o.qty()-o.used);
            if take>0 {
                *parts-=take;
                o.used+=take;
                o.last=day;
                return;
            }
        }
        self.requests.insert(firm.into(),*parts);
    }
    pub(in crate::formal_bootstrap) fn mastered(&self,owner:&str,id:&str,day:i64)->bool {
        id==TOPIC && self.observations.get(owner).is_some_and(|v|v.len()==STUDIES && v[STUDIES-1].closed<=day)
    }
}

impl InitialWorld {
    fn spare_limit(&self,p:&IndustrialPlant,peer:&str,day:i64,buy:bool)->i64 {
        if !self.player_directs(&p.organization()) {return MAX_AMOUNT;}
        self.technology_v2.spares.signed.get(&p.firm()).filter(|s|
            s.peer==peer && s.buy==buy && (1..=TERM).contains(&(day-s.day))).map_or(0,|s|s.limit)
    }

    fn spare_pair(&self,b:&IndustrialPlant,m:&IndustrialPlant,center:&str)->bool {
        b.firm()!=m.firm() && b.polity==m.polity && b.district_id==m.district_id
            && m.recipe=="machine_works"
            && self.enterprises.lines.get(&m.firm()).is_some_and(|l|l.state.operating_id()==Some(PM))
            && [b,m].into_iter().all(|p|self.maintenance_principal(p)==Some((p.organization(),p.firm()))
                && self.credit_center(p).ok().as_deref()==Some(center)
                && !self.org_registry.allocation.stopped(&p.organization(),"production"))
            && !self.org_registry.allocation.stopped(&b.organization(),"consumables")
    }

    fn spare_cash(&self,buyer:&str)->i64 {
        self.ledger.default_account(buyer).map_or(0,|a|
            (a.available-self.ledger.dividend_guard(a.account_id,buyer)).max(0))
    }

    pub(in crate::formal_bootstrap) fn settle_spares(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>,
        makers:&BTreeMap<String,Vec<String>>,trucks:&BTreeSet<String>)->io::Result<()> {
        let book=&mut self.technology_v2.spares;
        book.signed.retain(|_,s|day-s.day<=TERM);
        let requests=std::mem::take(&mut book.requests);
        let mut orders=std::mem::take(&mut book.orders);
        let mut busy=trucks.clone();
        for (firm,o) in &mut orders {
            if o.closed>0 {continue;}
            let pair=self.funded_site_base(firm).zip(self.funded_site_base(&o.maker));
            if o.expired(day) || pair.is_none_or(|(b,m)|!self.spare_pair(b,m,&o.center)
                || self.spare_limit(b,&o.maker,day,true)==0 || self.spare_limit(m,firm,day,false)==0
                || [b,m].into_iter().any(|p|self.player_directs(&p.organization())
                    && self.technology_v2.spares.signed.get(&p.firm()).is_some_and(|s|s.day>=o.opened))) {
                self.macro_economy.return_spares(&o.center,o.qty());
                o.closed=day;
                continue;
            }
            let Some(input)=local.get_mut(&o.center) else {continue};
            if o.cases.len()==CASES {
                self.inspect_spares(o,day,input)?;
            } else if !busy.contains(&o.maker) && requests.contains_key(firm) && self.pack_spares(o,day,input)? {
                busy.insert(o.maker.clone());
            }
        }
        for (buyer,parts) in requests {
            if orders.get(&buyer).is_some_and(|o|o.closed==0 || o.closed==day
                || o.price>0 && o.used<o.qty() || !o.expired(day)) {continue;}
            let Some(b)=self.funded_site_base(&buyer) else {continue};
            let Ok(center)=self.credit_center(b) else {continue};
            let Some(mills)=makers.get(&center) else {continue};
            let Some(input)=local.get_mut(&center) else {continue};
            let who=b.organization();
            let Some(maker)=mills.iter().find(|m|!busy.contains(*m)
                && self.enterprises.lines.get(*m).is_some_and(|l|self.spare_pair(b,&l.plant,&center)
                    && self.spare_limit(&l.plant,&buyer,day,false)>0 && self.spare_limit(b,m,day,true)>0)) else {continue};
            let sampled=self.technology_known_by(&who,TOPIC,day-1);
            let Some(target)=parts.checked_mul(7).filter(|n|(1..=1_000_000).contains(n)) else {continue};
            let mut o=Order{buyer:buyer.clone(),maker:maker.clone(),center,opened:day,target,sampled,
                cases:Vec::new(),checks:Vec::new(),closed:0,price:0,used:0,last:0};
            if self.pack_spares(&mut o,day,input)? {
                busy.insert(maker.clone());
                orders.insert(buyer,o);
            }
        }
        self.technology_v2.spares.orders=orders;
        Ok(())
    }

    fn pack_spares(&mut self,o:&mut Order,day:i64,input:&mut LocalInputs)->io::Result<bool> {
        let minute=day*MINUTES_PER_DAY;
        let m=&self.enterprises.lines[&o.maker].plant;
        let b=self.funded_site_base(&o.buyer).unwrap();
        let output=m.production_payment_reference(minute);
        let Some(shift)=self.truck_shift(b,day as u32) else {return Ok(false)};
        if self.ledger.disputed(&output) || self.ledger.disputed(&shift)
            || !shift_present(&self.ledger,m,day as u32,&output) {return Ok(false);}
        let qty=m.outputs["machinery"].saturating_mul(self.enterprises.industry_daily_batches.get(&o.maker)
            .copied().unwrap_or(0)).min(self.macro_economy.spare_output(&o.center)).min(o.target);
        let Some(rate)=self.macro_economy.local[&o.center].paid_sector_work(minute)[1].0
            .filter(|n|(1..=MAX_AMOUNT/32).contains(n)) else {return Ok(false)};
        if qty<=0 {return Ok(false);}
        let Some(quote)=self.macro_economy.factory_service_budget_quote(&o.center,&[("machinery",o.target*4)])
            else {return Ok(false)};
        let Some(expected)=quote.checked_add(rate*12) else {return Ok(false)};
        if o.cases.is_empty() && expected>self.spare_cash(&o.buyer).min(self.spare_limit(b,&o.maker,day,true)) {
            return Ok(false);
        }
        let n=o.cases.len();
        o.cases.push(Case{day,qty,rate,output,shift});
        if !self.spare_wage(o,day,input,1,rate,&o.key_pack(n))? {
            o.cases.pop();
            return Ok(false);
        }
        self.macro_economy.seal_spares(&o.center,qty);
        Ok(true)
    }

    fn spare_wage(&mut self,o:&Order,day:i64,input:&mut LocalInputs,hours:i64,rate:i64,id:&str)->io::Result<bool> {
        let b=self.funded_site_base(&o.buyer).unwrap();
        let Some(pool)=input.resources.district_budget(b.district_id) else {return Ok(false)};
        let Ok(work)=self.ledger.opening_class_account(&o.center,0) else {return Ok(false)};
        let cost=rate*hours;
        if self.macro_economy.spare_hours(&o.center,input.hours).min(*pool)<hours as f64
            || self.spare_cash(&o.buyer)<cost || o.paid()>self.spare_limit(b,&o.maker,day,true)
            || self.ledger.room_for_receipt(&work).unwrap_or(0)<cost {return Ok(false);}
        let payer=b.account();
        self.ledger.transfer(id,&payer,&work,cost,day*MINUTES_PER_DAY,"wage",&o.center)?;
        *pool-=hours as f64;
        input.hours-=hours as f64;
        Ok(true)
    }

    fn inspect_spares(&mut self,o:&mut Order,day:i64,input:&mut LocalInputs)->io::Result<()> {
        let n=o.checks.len();
        let minute=day*MINUTES_PER_DAY;
        if n<o.count() {
            let Some(rate)=self.macro_economy.local[&o.center].paid_sector_work(minute)[1].0
                .filter(|v|(1..=MAX_AMOUNT/32).contains(v)) else {return Ok(())};
            o.checks.push(Stamp{day,rate});
            if !self.spare_wage(o,day,input,2,rate,&o.key_check(n))? {o.checks.pop();return Ok(());}
            if o.failed() {
                self.macro_economy.return_spares(&o.center,o.qty());
                o.closed=day;
                return Ok(());
            }
        }
        if o.checks.len()<o.count() {return Ok(());}
        let b=self.funded_site_base(&o.buyer).unwrap();
        let market=self.macro_economy.markets()[&b.polity].id.clone();
        let seller=Ledger::market_account_id(&market);
        let payer=b.account();
        let Some(price)=self.macro_economy.factory_service_budget_quote(&o.center,&[("machinery",o.qty())]) else {return Ok(())};
        if price<=0 || price>self.spare_cash(&o.buyer)
            || price>self.spare_limit(b,&o.maker,day,true)-o.paid()
            || self.macro_economy.local[&o.center].receipts_due>MAX_AMOUNT-price
            || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<price {return Ok(());}
        self.ledger.with_market_seller(&market,|l|l.transfer(&o.key_sale(),&payer,&seller,price,minute,"goods","machinery"))?;
        self.macro_economy.deliver_spares(&o.center,o.qty(),price);
        o.price=price;
        o.closed=day;
        self.record_spare_study(o);
        Ok(())
    }

    fn record_spare_study(&mut self,o:&Order) {
        let buyer=self.funded_site_base(&o.buyer).unwrap().organization();
        let maker=self.funded_site_base(&o.maker).unwrap().organization();
        let book=&mut self.technology_v2.spares;
        book.examples.entry(buyer.clone()).or_insert_with(||o.clone());
        for (owner,peer) in [(&buyer,&maker),(&maker,&buyer)] {
            if !self.technology_known_by(owner,SUBJECT,o.opened-1)
                || self.research_committed_from(owner,TOPIC).is_some()
                || self.technology_known_by(owner,TOPIC,o.closed-1) {continue;}
            let gap=self.spare_interval(peer,o.opened);
            let rows=self.technology_v2.spares.observations.entry(owner.clone()).or_default();
            if rows.len()<STUDIES && rows.last().is_none_or(|v|o.closed-v.closed>=gap) {
                rows.push(o.clone());
            }
        }
    }

    fn spare_interval(&self,peer:&str,day:i64)->i64 {
        let length=i64::from(self.technologies()[TOPIC].research_days.div_ceil(4));
        if self.technology_known_by(peer,TOPIC,day-1) {length} else {length*2}
    }

    pub(in crate::formal_bootstrap) fn spare_site(&self,owner:&str)->bool {
        let Some(o)=self.technology_v2.spares.examples.get(owner) else {return false};
        self.funded_site_base(&o.buyer).zip(self.funded_site_base(&o.maker))
            .is_some_and(|(b,m)|b.organization()==owner && self.spare_pair(b,m,&o.center))
    }

    pub(in crate::formal_bootstrap) fn spare_record(&self,owner:&str,day:i64)->bool {
        self.technology_v2.spares.examples.get(owner).is_some_and(|o|o.closed<=day)
    }

    pub(in crate::formal_bootstrap) fn spare_choices(&self,owner:&str)->Vec<(String,String)> {
        let mut rows=Vec::new();
        let Some(f)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return rows};
        let Some(p)=self.funded_site_base(f) else {return rows};
        if self.clock.current_date().year<1929 || !self.player_directs(owner) || p.organization()!=owner {return rows;}
        let book=&self.technology_v2.spares;
        let now=self.clock.current_day();
        let money=self.organization_currency(owner);
        for o in book.orders.values().filter(|o|o.buyer==f || o.maker==f) {
            let buyer=o.buyer==f;
            let Some(q)=self.funded_site_base(if buyer {&o.maker} else {&o.buyer}) else {continue};
            let policy=if o.sampled {"首尾抽验"} else {"逐箱验收"};
            let state=if o.closed==0 {format!("封箱 {}/4 · 已验 {}/{}",o.cases.len(),o.checks.len(),o.count())}
                else if o.price==0 {
                    if o.failed() {"超差整退".into()} else {"撤单退回".into()}
                } else {
                    let short=(4*o.target-o.qty())*3500;
                    if buyer {format!("实收 {}克 · 短交 {short}克 · 已领用 {}克",o.qty()*3500,o.used*3500)}
                    else {format!("已交割 {}克",o.qty()*3500)}
                };
            let cost=if buyer {format!(" · 工资及货款 {}",money.amount(o.paid()+o.price))} else {String::new()};
            rows.push((String::new(),format!("备件 · {} · {policy} · {state}{cost}",q.name)));
        }
        if let Some(s)=book.signed.get(f) {
            rows.push((format!("off:{}:{}",s.day,s.peer),format!("撤销备件委托 · 第{}日到期 · 待验件整退，已付工时不退",s.day+TERM)));
            return rows;
        }
        let Ok(center)=self.credit_center(p) else {return rows};
        let maker=self.enterprises.lines.get(f).is_some_and(|l|l.state.operating_id()==Some(PM));
        for (peer,l) in &self.enterprises.lines {
            let q=&l.plant;
            if self.spare_pair(p,q,&center) {
                let free=self.spare_cash(f);
                for cap in [free/100,free/10].into_iter().filter(|n|*n>0) {
                    let policy=if self.technology_known_by(owner,TOPIC,now) {"只验首尾，漏检短重须另补"}
                        else {"逐箱验收，每日一箱"};
                    rows.push((format!("buy:{now}:{cap}:{peer}"),format!(
                        "向{}订四批备件 · 每批按本班七日用量 · {policy} · 超差整退 · 28日工资及货款上限 {}",
                        q.name,money.amount(cap))));
                }
            }
            if maker && self.spare_pair(q,p,&center) {
                rows.push((format!("sell:{now}:{peer}"),format!("向{}供四批备件 · 28日 · 按实交收，拒收回原市场",q.name)));
            }
        }
        rows
    }

    pub(in crate::formal_bootstrap) fn sign_spares(&mut self,owner:&str,key:&str)->io::Result<()> {
        self.ensure_no_incomplete_day()?;
        self.check_leisure()?;
        if key.is_empty() || !self.spare_choices(owner).iter().any(|(k,_)|k==key) {
            return Err(invalid("备件报价或厂权已变化"));
        }
        let firm=self.organization(owner).unwrap().firm.clone().unwrap();
        let day=self.clock.current_day();
        let signed=&mut self.technology_v2.spares.signed;
        if key.starts_with("off:") {signed.remove(&firm);return Ok(());}
        let tail=key.splitn(3,':').nth(2).unwrap();
        let (limit,peer)=if key.starts_with("buy:") {
            let (n,p)=tail.split_once(':').unwrap();
            (n.parse::<i64>().unwrap(),p)
        } else {(MAX_AMOUNT,tail)};
        signed.insert(firm,Permit{peer:peer.into(),day,limit,buy:key.starts_with("buy:")});
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn spare_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        if !out.has(TOPIC) {return;}
        let Some(f)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return};
        let Some(o)=self.technology_v2.spares.orders.get(f).filter(|o|o.sampled) else {return};
        let Some(m)=self.funded_site_base(&o.maker) else {return};
        if o.checks.is_empty() && o.closed==0 {out.signed(TOPIC,o.opened,&m.name,"备件首尾两箱待验");}
        if let Some(c)=o.checks.last() {
            out.used(TOPIC,c.day,&m.name,o.checks.len() as i64,if o.failed() {"箱，超差整退"} else {"箱"});
        }
    }

    pub(in crate::formal_bootstrap) fn spare_evidence(&self,owner:&str)
        ->Option<(&'static str,usize,u32,(&'static str,&'static str))> {
        let v=self.technology_v2.spares.observations.get(owner)?;
        Some((TOPIC,v.len(),v.last()?.closed as u32,("具名机械备件交收复核","单")))
    }

    pub(in crate::formal_bootstrap) fn spare_receipts(&self)->impl Iterator<Item=String>+'_ {
        let b=&self.technology_v2.spares;
        b.orders.values().chain(b.examples.values()).chain(b.observations.values().flatten()).flat_map(|o|{
            let mut ids=Vec::new();
            for (n,c) in o.cases.iter().enumerate() {
                ids.extend([o.key_pack(n),c.output.clone(),c.shift.clone()]);
            }
            ids.extend((0..o.checks.len()).map(|n|o.key_check(n)));
            if o.price>0 {ids.push(o.key_sale());}
            ids
        })
    }

    pub(in crate::formal_bootstrap) fn validate_spares(&self,trucks:&BTreeSet<(Option<&str>,u32)>)->io::Result<()> {
        let book=&self.technology_v2.spares;
        let now=self.clock.current_day();
        if book.signed.iter().any(|(f,s)|!(0..=now).contains(&s.day) || now-s.day>TERM
            || !(1..=MAX_AMOUNT).contains(&s.limit) || self.funded_site_base(f).is_none()
            || self.funded_site_base(&s.peer).is_none() || f==&s.peer) {
            return Err(invalid("invalid parts order mandate"));
        }
        let mut slots=BTreeMap::new();
        for o in book.orders.values().chain(book.examples.values()).chain(book.observations.values().flatten()) {
            if !self.valid_spares(o) {return Err(invalid("invalid inspected parts delivery"));}
            for (i,c) in o.cases.iter().enumerate() {
                if trucks.contains(&(Some(o.maker.as_str()),c.day as u32))
                    || slots.insert((&o.maker,c.day),o.key_pack(i)).is_some_and(|k|k!=o.key_pack(i)) {
                    return Err(invalid("duplicate machine works delivery"));
                }
            }
        }
        if book.orders.iter().any(|(f,o)|f!=&o.buyer)
            || book.examples.iter().any(|(id,o)|o.price<=0 || self.funded_site_base(&o.buyer).unwrap().organization()!=*id)
        {return Err(invalid("wrong machine parts customer"));}
        for (owner,rows) in &book.observations {
            let mut prev=0;
            if rows.is_empty() || rows.len()>STUDIES {return Err(invalid("invalid weighing count"));}
            for o in rows {
                let buyer=self.funded_site_base(&o.buyer).unwrap().organization();
                let maker=self.funded_site_base(&o.maker).unwrap().organization();
                let peer=if owner==&buyer {&maker} else {&buyer};
                if o.price<=0 || owner!=&buyer && owner!=&maker
                    || !self.technology_known_by(owner,SUBJECT,o.opened-1)
                    || prev>0 && o.closed-prev<self.spare_interval(peer,o.opened) {
                    return Err(invalid("invalid party or spacing of weighing observations"));
                }
                prev=o.closed;
            }
        }
        Ok(())
    }

    fn valid_spares(&self,o:&Order)->bool {
        let now=self.clock.current_day();
        let Some(b)=self.funded_site_base(&o.buyer) else {return false};
        let Some(m)=self.funded_site_base(&o.maker) else {return false};
        let Some(node)=self.macro_economy.local.get(&o.center) else {return false};
        let Ok(worker)=self.ledger.opening_class_account(&o.center,0) else {return false};
        if b.polity!=m.polity || b.district_id!=m.district_id || node.unit!=b.polity || o.buyer==o.maker
            || m.recipe!="machine_works" || !(1..=now).contains(&o.opened)
            || crate::calendar::date_at_day(o.opened-1).0<1929
            || !(7..=1_000_000).contains(&o.target) || o.target%7!=0
            || o.cases.is_empty() || o.cases.len()>CASES || o.cases[0].day!=o.opened
            || o.cases.len()!=CASES && !o.checks.is_empty() || o.checks.len()>o.count()
            || o.sampled && !self.technology_known_by(&b.organization(),TOPIC,o.opened-1)
            || o.closed==0 && o.expired(now) || o.closed>now {return false;}
        let payer=b.account();
        let paid=|id:&str,day:i64,n:i64|self.ledger.payment_minute(id)==Some(day*MINUTES_PER_DAY)
            && self.ledger.has_payment(id,&payer,&worker,n,"wage",&o.center);
        let mut prev=0;
        for (i,c) in o.cases.iter().enumerate() {
            if !(prev+1..=now).contains(&c.day) || o.expired(c.day) || !(1..=o.target).contains(&c.qty)
                || !(1..=MAX_AMOUNT/32).contains(&c.rate) || !paid(&o.key_pack(i),c.day,c.rate)
                || self.enterprises.lines.get(&o.maker).and_then(|l|l.method_on(c.day)).is_none_or(|p|p.id!=PM)
                || c.output!=m.production_payment_reference(c.day*MINUTES_PER_DAY)
                || !shift_present(&self.ledger,m,c.day as u32,&c.output)
                || !shift_present(&self.ledger,b,c.day as u32,&c.shift) {return false;}
            prev=c.day;
        }
        for (i,c) in o.checks.iter().enumerate() {
            if !(prev+1..=now).contains(&c.day) || o.expired(c.day)
                || !(1..=MAX_AMOUNT/32).contains(&c.rate) || !paid(&o.key_check(i),c.day,2*c.rate)
                || o.short(o.index(i)) && o.closed!=c.day {return false;}
            prev=c.day;
        }
        if o.closed!=0 && (o.closed<prev || o.closed-o.opened>TERM) {return false;}
        if o.price==0 {return o.used==0 && o.last==0 && self.ledger.payment_minute(&o.key_sale()).is_none();}
        let market=Ledger::market_account_id(&self.macro_economy.markets()[&b.polity].id);
        o.checks.len()==o.count() && !o.failed() && o.price>0 && o.closed>=prev && !o.expired(o.closed)
            && (0..=o.qty()).contains(&o.used)
            && (o.used==0 && o.last==0 || o.used>0 && (o.closed+1..=now).contains(&o.last))
            && self.ledger.payment_minute(&o.key_sale())==Some(o.closed*MINUTES_PER_DAY)
            && self.ledger.has_payment(&o.key_sale(),&payer,&market,o.price,"goods","machinery")
    }
}
