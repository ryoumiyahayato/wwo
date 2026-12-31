use super::*;
use crate::formal_bootstrap::technology_v2::tariff_shift_present as shift_present;

// Simulation units in kg. One 1000 kg cut gives 900 kg motor spirit and
// 100 kg solvent. The next wash consumes the old solvent, never the catalyst.
// The first fill also buys a 1.1 t motor tank, a separate 100 kg receiver
// and a catalytic unit. Every run replaces the catalyst charge.
const TOPIC:&str="catalytic_refining";
const TERM:i64=28;
const YIELD:i64=900;
const CAPACITY:i64=1100;
const WASH:i64=100;
const CATALYST:i64=5;

#[derive(Default,Deserialize,Serialize)]
#[serde(default,deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct Book {
    first:BTreeMap<String,Offer>,
    offers:BTreeMap<String,Offer>,
    signed:BTreeMap<String,(i64,i64)>,
    tanks:BTreeMap<String,Tank>,
}

#[derive(Clone,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Offer {
    day:u32,firm:String,center:String,shift:String,customer:String,run:String,
    feed:i64,rate:i64,chemicals:i64,coal:i64,kit:i64,
}

#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Tank {
    installed:Offer,
    last:Option<Offer>,
    fills:u32,
    prior:Option<u32>,
    // Only the most recent fill and its withdrawals remain open.
    carry:i64,
    draws:BTreeMap<String,i64>,
    solvent:i64,
}

impl Tank {
    fn batch(&self)->&Offer {self.last.as_ref().unwrap_or(&self.installed)}
    fn price(&self,kg:i64)->Option<i64> {
        if !(1..=CAPACITY).contains(&kg) {return None;}
        let o=self.batch();
        // Spread indivisible centimes over the first twenty actual fills.
        let kit=self.installed.kit;
        let n=i64::from(self.fills);
        let charge=if n<=20 {kit/20+i64::from(n<=kit%20)} else {0};
        let cost=(o.total()?-o.kit).checked_add(charge)?;
        i64::try_from((i128::from(kg)*i128::from(cost)*11+i128::from(10*YIELD-1))/i128::from(10*YIELD)).ok()
    }
    fn remaining(&self)->Option<i64> {
        let mut left=self.carry.checked_add(YIELD)?;
        for kg in self.draws.values() {
            if !(1..=left).contains(kg) {return None;}
            left-=kg;
        }
        Some(left)
    }
}
impl Book {
    pub(in crate::formal_bootstrap) fn empty(&self)->bool {
        self.first.is_empty() && self.offers.is_empty() && self.tanks.is_empty() && self.signed.is_empty()
    }
}
impl Offer {
    fn batch(&self)->String {format!("refining:{}:{}",self.firm,self.day)}
    fn hours(&self)->i64 {if self.kit>0 {16} else {8}}
    fn items(install:bool)->Vec<(&'static str,i64)> {
        let mut items=vec![("industrial_chemicals",CATALYST+if install {WASH} else {0}),("coal",40)];
        if install {items.push(("machinery",500));}
        items
    }
    fn total(&self)->Option<i64> {
        if self.kit<0 || [self.rate,self.feed,self.chemicals,self.coal].iter().any(|n|*n<=0) {return None;}
        self.rate.checked_mul(self.hours())?.checked_add(self.feed)?.checked_add(self.chemicals)?
            .checked_add(self.coal)?.checked_add(self.kit).filter(|n|*n<=MAX_AMOUNT)
    }
    fn rows(&self,market:&str,workers:&str)->Vec<(String,String,i64,&'static str,String)> {
        let batch=self.batch();
        let mut bills=Vec::new();
        for (g,n) in [("kerosene",self.feed),("industrial_chemicals",self.chemicals),("coal",self.coal),("machinery",self.kit)] {
            if n>0 {bills.push((format!("{batch}:{g}"),market.into(),n,"goods",g.into()));}
        }
        bills.push((format!("{batch}:wage"),workers.into(),self.rate*self.hours(),"wage",batch));
        bills
    }
    fn records(&self)->[String;3] {[self.shift.clone(),self.run.clone(),self.batch()]}
}

impl InitialWorld {
    fn refinery_open(&self,p:&IndustrialPlant)->bool {
        p.recipe=="oil_refinery" && self.maintenance_principal(p)==Some((p.organization(),p.firm()))
            && !self.org_registry.allocation.stopped(&p.organization(),"consumables")
            && !self.org_registry.allocation.stopped(&p.organization(),"production")
    }
    fn refining_offer(&self,day:u32,p:&IndustrialPlant,center:&str,input:&mut LocalInputs)->Option<Offer> {
        let firm=p.firm();
        let tank=self.technology_v2.refining.tanks.get(&firm);
        if tank.is_some_and(|t|t.solvent!=WASH || t.batch().center!=center
            || t.remaining().is_none_or(|left|left+YIELD>CAPACITY) || t.batch().day>=day)
            || self.enterprises.lines.get(&firm)?.state.operating_id()!=Some("oil_refinery.cracking")
            || p.outputs.get("kerosene")? < &1000 || !self.refinery_open(p) {return None;}
        let minute=i64::from(day)*MINUTES_PER_DAY;
        let shift=p.production_payment_reference(minute);
        if !shift_present(&self.ledger,p,day,&shift) || self.ledger.disputed(&shift) {return None;}
        let (customer,run)=self.refining_demand(&firm,center,day)?;
        let economy=&self.macro_economy;
        let node=economy.local.get(center)?;
        let rate=node.paid_sector_work(minute)[1].0?;
        let hours=if tank.is_none(){16}else{8};
        if *input.resources.district_budget(p.district_id)?<hours as f64 {return None;}
        let feed=economy.refinery_cut(center,input.hours,hours)?;
        let prices=Offer::items(tank.is_none()).into_iter().map(|(g,n)|
            economy.construction_input_quote(&p.polity,center,g,n)).collect::<io::Result<Vec<_>>>().ok()?;
        let o=Offer{day,firm,center:center.into(),shift,customer,run,feed,rate,
            chemicals:prices[0],coal:prices[1],kit:prices.get(2).copied().unwrap_or_default()};
        let total=o.total()?;
        let account=self.ledger.default_account(&o.firm)?;
        let worker=self.ledger.opening_class_account(center,0).ok()?;
        let market=Ledger::market_account_id(&economy.markets()[&p.polity].id);
        let materials=total-rate*hours;
        if self.ledger.has_payment_batch(&o.batch()) || account.account_id!=p.account()
            || MAX_AMOUNT-node.receipts_due<materials
            || self.ledger.room_for_receipt(&market).unwrap_or(MAX_AMOUNT)<materials
            || self.ledger.room_for_receipt(&worker)?<rate*hours
            || account.available-self.ledger.dividend_guard(account.account_id,&o.firm)<total {return None;}
        Some(o)
    }

    pub(super) fn settle_refining(&mut self,boundary:GameClock,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()> {
        if boundary.current_date().year<1936 {return Ok(());}
        let today=boundary.current_day();
        let day=today as u32;
        let book=&mut self.technology_v2.refining;
        book.signed.retain(|_,(d,_)|today-*d<=TERM);
        book.offers.retain(|_,o|today-i64::from(o.day)<=TERM);
        let sites:Vec<_>=self.enterprises.industry_daily_batches.iter()
            .filter(|(f,n)|**n>0 && self.enterprises.lines.get(*f).is_some_and(|l|l.plant.recipe=="oil_refinery"))
            .map(|(f,_)|f.clone()).collect();
        for firm in sites {
            let p=&self.enterprises.lines[&firm].plant;
            let Ok(center)=self.credit_center(p) else {continue};
            let Some(input)=local.get_mut(&center) else {continue};
            let Some(o)=self.refining_offer(day,p,&center,input) else {continue};
            let ready=self.technology_known_by(&p.organization(),TOPIC,today-1)
                && if self.player_directs(&p.organization()) {
                    self.technology_v2.refining.signed.get(&firm).is_some_and(|&(d,n)|d<today && o.total().unwrap()<=n)
                } else {
                    self.ledger.default_account(&firm).is_some_and(|a|
                        o.total().unwrap()<=(a.available-self.ledger.dividend_guard(a.account_id,&firm))/4)
                };
            let book=&mut self.technology_v2.refining;
            book.first.entry(firm.clone()).or_insert_with(||o.clone());
            if !ready {book.offers.insert(firm,o);continue;}
            let minute=today*MINUTES_PER_DAY;
            let payer=p.account();
            let market=self.macro_economy.markets()[&p.polity].id.clone();
            let worker=self.ledger.opening_class_account(&center,0)?;
            let rows=o.rows(&Ledger::market_account_id(&market),&worker);
            let legs:Vec<_>=rows.iter().map(|(id,to,n,kind,r)|PaymentLeg{
                id,from:&payer,to,amount:*n,kind,reference:r}).collect();
            let ledger=&mut self.ledger;
            self.macro_economy.purchase_construction_inputs(&p.polity,&center,&Offer::items(o.kit>0),|prices|{
                if prices!=&[o.chemicals,o.coal,o.kit][..prices.len()] {return Err(invalid("催化装置与耗材报价已变"));}
                ledger.with_market_seller(&market,|l|l.batch_payment(&o.batch(),&legs,minute,&BTreeMap::new()))
            })?;
            self.macro_economy.take_refinery_cut(&center,o.feed);
            *input.resources.district_budget(p.district_id).unwrap()-=o.hours() as f64;
            input.hours-=o.hours() as f64;
            book.signed.remove(&firm);
            book.offers.remove(&firm);
            if let Some(t)=book.tanks.get_mut(&firm) {
                t.carry=t.remaining().unwrap();
                t.prior=Some(t.batch().day);
                t.fills+=1;
                t.draws.clear();
                t.solvent-=WASH;
                t.last=Some(o);
                t.solvent+=WASH;
            } else {
                book.tanks.insert(firm,Tank{installed:o,last:None,fills:1,prior:None,carry:0,draws:BTreeMap::new(),solvent:WASH});
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn petrol_quote(&self,center:&str,kg:i64)->Option<(String,i64)> {
        self.technology_v2.refining.tanks.iter().filter_map(|(f,t)|{
            let p=self.funded_site_base(f)?;
            let o=t.batch();
            let account=p.account();
            let price=t.price(kg)?;
            if o.center!=center || t.remaining()?<kg || self.credit_center(p).ok()?.as_str()!=center
                || self.ledger.disputed(&o.shift) || self.ledger.disputed(&format!("{}:kerosene",o.batch()))
                || self.ledger.room_for_receipt(&account)?<price || !self.refinery_open(p) {return None;}
            Some((account,price))
        }).min_by_key(|(_,price)|*price)
    }

    pub(in crate::formal_bootstrap) fn collect_petrol(&mut self,center:&str,kg:i64,account:&str,oil_id:&str) {
        let firm=self.ledger.registered_account_owner(account).expect("quoted refinery");
        let tank=self.technology_v2.refining.tanks.get_mut(firm).expect("quoted fuel tank");
        debug_assert_eq!(tank.batch().center,center);
        debug_assert!(tank.remaining().is_some_and(|qty|qty>=kg));
        tank.draws.insert(oil_id.to_owned(),kg);
    }

    pub(in crate::formal_bootstrap) fn petrol_reference(&self,account:&str,kg:i64)->Option<String> {
        let firm=self.ledger.registered_account_owner(account)?;
        let t=self.technology_v2.refining.tanks.get(firm)?;
        Some(format!("gasoline:{}:{kg}",t.batch().day))
    }

    pub(in crate::formal_bootstrap) fn valid_petrol_delivery(&self,center:&str,kg:i64,account:&str,oil_id:&str,reference:&str)->bool {
        let Some(firm)=self.ledger.registered_account_owner(account) else {return false};
        let Some(t)=self.technology_v2.refining.tanks.get(firm) else {return false};
        let Some(at)=self.ledger.payment_minute(oil_id) else {return false};
        let Some(pay)=self.ledger.payment(oil_id) else {return false};
        let Some(owner)=self.ledger.payment_party(oil_id,true) else {return false};
        let treasury=format!("account:treasury:{owner}");
        let buyer=if self.ledger.registered_account_owner(&treasury)==Some(owner) {treasury.as_str()}
            else if let Some(wallet)=self.ledger.default_account(owner) {wallet.account_id}
            else {return false};
        let day=at/MINUTES_PER_DAY;
        let o=t.batch();
        let Some(batch)=reference.split(':').nth(1).and_then(|v|v.parse::<u32>().ok()) else {return false};
        o.center==center && (1..=CAPACITY).contains(&kg) && day>=i64::from(t.installed.day)
            && batch>=t.installed.day && i64::from(batch)<=day && reference==format!("gasoline:{batch}:{kg}")
            && buyer!=account && self.ledger.has_payment(oil_id,buyer,account,pay.amount,"goods",reference)
            && if batch==o.day {t.draws.get(oil_id)==Some(&kg) && t.price(kg)==Some(pay.amount)}
                else {t.prior.is_some_and(|d|batch<=d && (day<i64::from(o.day) || day==i64::from(o.day) && batch==d))
                    && !t.draws.contains_key(oil_id)}
    }

    pub(in crate::formal_bootstrap) fn refining_site(&self,owner:&str)->bool {
        let Some(f)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return false};
        let Some(o)=self.technology_v2.refining.offers.get(f) else {return false};
        let Some(l)=self.enterprises.lines.get(f) else {return false};
        (0..=TERM).contains(&(self.clock.current_day()-i64::from(o.day)))
            && self.refinery_open(&l.plant) && l.plant.organization()==owner
            && l.state.operating_id()==Some("oil_refinery.cracking")
            && self.credit_center(&l.plant).ok().as_ref()==Some(&o.center)
            && !self.ledger.disputed(&o.shift) && !self.ledger.disputed(&o.run)
    }

    pub(in crate::formal_bootstrap) fn refining_record(&self,owner:&str,day:i64)->bool {
        self.organization(owner).and_then(|o|o.firm.as_deref())
            .and_then(|f|self.technology_v2.refining.first.get(f))
            .is_some_and(|o|i64::from(o.day)<=day && self.funded_site_base(&o.firm).is_some_and(|p|p.organization()==owner))
    }

    pub(in crate::formal_bootstrap) fn refining_receipts(&self)->impl Iterator<Item=String>+'_ {
        let b=&self.technology_v2.refining;
        b.first.values().chain(b.offers.values()).chain(b.tanks.values().flat_map(|t|
            std::iter::once(&t.installed).chain(&t.last))).flat_map(Offer::records)
            .chain(b.tanks.values().flat_map(|t|t.draws.keys().cloned()))
    }

    fn valid_refining_offer(&self,firm:&str,o:&Offer,paid:bool)->bool {
        let Some(p)=self.funded_site_base(firm) else {return false};
        let day=i64::from(o.day);
        let minute=day*MINUTES_PER_DAY;
        let Some(customer)=self.funded_site_base(&o.customer) else {return false};
        let Some(run)=self.ledger.payment_minute(&o.run) else {return false};
        if o.firm!=firm || o.total().is_none() || day>self.clock.current_day()
            || crate::calendar::date_at_day(day).0<1936 || p.recipe!="oil_refinery"
            || self.macro_economy.local.get(&o.center).is_none_or(|n|n.unit!=p.polity)
            || o.customer==firm || p.polity!=customer.polity || !(0..=TERM).contains(&(day-run/MINUTES_PER_DAY))
            || o.run!=format!("truck:{}:{}:oil",o.customer,run/MINUTES_PER_DAY)
            || self.ledger.payment_party(&o.run,true)!=Some(o.customer.as_str())
            || self.enterprises.lines.get(firm).and_then(|l|l.method_on(day)).is_none_or(|m|m.id!="oil_refinery.cracking")
            || o.shift!=p.production_payment_reference(minute) || !shift_present(&self.ledger,p,o.day,&o.shift) {return false;}
        if !paid {return true;}
        if !self.technology_known_by(&p.organization(),TOPIC,day-1) || !self.ledger.has_payment_batch(&o.batch()) {return false;}
        let Ok(worker)=self.ledger.opening_class_account(&o.center,0) else {return false};
        let market=Ledger::market_account_id(&self.macro_economy.markets()[&p.polity].id);
        o.rows(&market,&worker).into_iter().all(|(key,to,amount,kind,reference)|
            self.ledger.payment_minute(&key)==Some(minute)
                && self.ledger.has_payment(&key,&p.account(),&to,amount,kind,&reference))
    }

    pub(in crate::formal_bootstrap) fn validate_refining(&self)->io::Result<()> {
        let b=&self.technology_v2.refining;
        if b.first.iter().chain(&b.offers).any(|(f,o)|!self.valid_refining_offer(f,o,false))
            || b.signed.iter().any(|(f,(d,n))|!b.first.contains_key(f) || !(0..=self.clock.current_day()).contains(d)
                || !(1..=MAX_AMOUNT).contains(n))
            || b.tanks.iter().any(|(f,t)|{
                let Some(p)=self.funded_site_base(f) else {return true};
                t.installed.kit<=0 || !self.valid_refining_offer(f,&t.installed,true)
                    || !b.first.contains_key(f) || t.solvent!=WASH || t.remaining().is_none()
                    || !(1..=t.batch().day.saturating_sub(t.installed.day).saturating_add(1)).contains(&t.fills)
                    || (t.fills==1)!=t.last.is_none() || t.prior.is_some()!=t.last.is_some()
                    || t.prior.is_some_and(|d|d<t.installed.day || d>=t.batch().day || (t.fills==2)!=(d==t.installed.day))
                    || !(0..=CAPACITY-YIELD).contains(&t.carry) || t.last.is_none() && t.carry!=0
                    || t.last.as_ref().is_some_and(|o|o.kit!=0 || o.day<=t.installed.day || o.center!=t.installed.center
                        || !self.valid_refining_offer(f,o,true))
                    || t.draws.iter().any(|(key,kg)|!self.valid_petrol_delivery(&t.installed.center,*kg,&p.account(),key,
                        &format!("gasoline:{}:{kg}",t.batch().day)))
            }) {return Err(invalid("催化炼油的裂化班、设备、原料或领油凭据不符"));}
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn refining_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        if !out.has(TOPIC) {return;}
        let Some(f)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return};
        let Some(p)=self.funded_site_base(f) else {return};
        let b=&self.technology_v2.refining;
        if let Some((d,_))=b.signed.get(f) {out.signed(TOPIC,*d,&p.name,"一批车用汽油");}
        if let Some(t)=b.tanks.get(f) {
            out.installed(TOPIC,i64::from(t.installed.day),&p.name,"催化装置与分罐");
            out.used(TOPIC,i64::from(t.batch().day),&p.name,YIELD,"千克车用汽油");
        }
    }

    pub(in crate::formal_bootstrap) fn refining_choices(&self,owner:&str)->Vec<(String,String)> {
        let mut rows=Vec::new();
        let Some(f)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return rows};
        if !self.player_directs(owner) {return rows;}
        let b=&self.technology_v2.refining;
        if let Some(t)=b.tanks.get(f) {
            rows.push((String::new(),format!("汽油罐余{} / {CAPACITY}千克 · 洗涤馏分{} / {WASH}千克",t.remaining().unwrap_or(0),t.solvent)));
        }
        if let Some((day,_))=b.signed.get(f) {
            rows.push((format!("cancel:{day}"),format!("撤回炼油单 · 有效至第{}日",day+TERM)));
        } else if self.refining_site(owner) && self.technology_known_by(owner,TOPIC,self.clock.current_day()) {
            let o=&b.offers[f];
            let cost=o.total().unwrap();
            let label=if o.kit>0 {"安装装置及分罐，首批购洗涤料"} else {"复用100千克洗涤馏分"};
            rows.push((format!("batch:{}:{cost}",o.day),format!("签一批 · {label} · 分流1000千克煤油，每批另购催化料5千克、煤40千克 · {}工时 · 汽油900千克、馏分100千克 · 28日限{}",
                o.hours(),self.organization_currency(owner).amount(cost))));
        }
        rows
    }

    pub(in crate::formal_bootstrap) fn sign_refining(&mut self,owner:&str,key:&str)->io::Result<()> {
        if key.is_empty() || !self.refining_choices(owner).iter().any(|(k,_)|k==key) {return Err(invalid("炼油单条件已变"));}
        let f=self.organization(owner).unwrap().firm.clone().unwrap();
        let b=&mut self.technology_v2.refining;
        if key.starts_with("cancel:") {b.signed.remove(&f);}
        else {let cost=b.offers[&f].total().unwrap();b.signed.insert(f,(self.clock.current_day(),cost));}
        Ok(())
    }
}
