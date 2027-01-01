use super::*;
use crate::formal_bootstrap::technology_v2::tariff_shift_present as shift_present;
use crate::formal_ledger::TRANSPORT_ACCOUNT;

const TOPIC:&str="quick_freezing";
const TERM:i64=28;

#[derive(Default,Deserialize,Serialize)]
#[serde(default,deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct Book {
    first:BTreeMap<String,Offer>,
    offers:BTreeMap<String,Offer>,
    signed:BTreeMap<String,(i64,i64)>,
    installed:BTreeMap<String,Offer>,
    last:BTreeMap<String,Offer>,
}
impl Book {
    pub(in crate::formal_bootstrap) fn empty(&self)->bool {
        self.first.is_empty() && self.offers.is_empty() && self.signed.is_empty()
            && self.installed.is_empty() && self.last.is_empty()
    }
}

#[derive(Clone,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Offer {
    day:u32,firm:String,center:String,station:String,carrier:String,shift:String,
    install:bool,travel:i64,freight:i64,hours:i64,rate:i64,prices:Vec<i64>,
}
impl Offer {
    fn batch(&self)->String {format!("frozen:{}:{}",self.firm,self.day)}
    fn room(&self)->String {format!("cold:room:{}:{}",self.center,i64::from(self.day)*MINUTES_PER_DAY)}
    // Scenario loads for a one-tonne blast freezer plus cold plates.
    // The shop has a dedicated case. It never claims ordinary quay tonnage.
    fn lots(&self)->Vec<(&'static str,i64)> {
        let mut lots=vec![("electricity_service",120+12*(self.travel+7)),("industrial_chemicals",5)];
        if self.install {lots.extend([("machinery",500),("steel",200),("copper",25)]);}
        lots
    }
    fn total(&self)->Option<i64> {
        let prep=if self.install {24} else {8};
        if !(1..=7).contains(&self.travel) || !(1..=23).contains(&self.freight)
            || !(prep+1..=prep+57).contains(&self.hours) || self.rate<=0
            || self.prices.len()!=self.lots().len() || self.prices.iter().any(|&n|n<=0) {return None;}
        self.prices.iter().try_fold(self.rate.checked_mul(self.hours)?.checked_add(self.freight)?,
            |sum,&n|sum.checked_add(n)).filter(|n|*n<=MAX_AMOUNT)
    }
    fn rows(&self,market:&str,workers:&str)->Vec<(String,String,i64,&'static str,String)> {
        let b=self.batch();
        let mut bills=Vec::new();
        for ((g,_),&n) in self.lots().into_iter().zip(&self.prices) {
            bills.push((format!("{b}:{g}"),market.to_owned(),n,"goods",g.to_owned()));
        }
        bills.push((format!("{b}:cart"),self.carrier.clone(),self.freight,"service_fee",self.station.clone()));
        bills.push((format!("{b}:wage"),workers.to_owned(),self.rate*self.hours,"wage",b));
        bills
    }
}

impl InitialWorld {
    fn freezer_open(&self,p:&IndustrialPlant)->bool {
        p.recipe=="meat_processing" && self.maintenance_principal(p)==Some((p.organization(),p.firm()))
            && !self.org_registry.allocation.stopped(&p.organization(),"consumables")
            && !self.org_registry.allocation.stopped(&p.organization(),"production")
    }
    fn freezer_room(&self,center:&str,day:i64)->bool {
        let minute=day*MINUTES_PER_DAY;
        self.macro_economy.quay_shift(center).is_some_and(|(at,_,_)|at==minute)
            && self.ledger.has_payment_batch(&format!("cold:room:{center}:{minute}"))
    }
    fn freezer_offer(&self,day:u32,p:&IndustrialPlant,center:&str,input:&mut LocalInputs)->Option<Offer> {
        let firm=p.firm();
        let today=i64::from(day);
        let minute=today*MINUTES_PER_DAY;
        let economy=&self.macro_economy;
        if !self.freezer_open(p) || *p.outputs.get("meat")?<1000
            || !self.freezer_room(center,today) || !economy.spare_freezer_output(center,today) {return None;}
        let shift=p.production_payment_reference(minute);
        if !shift_present(&self.ledger,p,day,&shift) || self.ledger.disputed(&shift) {return None;}
        let installed=self.technology_v2.freezing.installed.get(&firm);
        let install=installed.is_none();
        let (station,travel,freight,hours)=economy.freezer_route(center,today,p.district_id,input,install)?;
        if installed.is_some_and(|o|o.center!=center || o.station!=station || o.day>=day) {return None;}
        let carrier=self.bulk_carriers().remove(&station).unwrap_or_else(||TRANSPORT_ACCOUNT.into());
        if carrier!=TRANSPORT_ACCOUNT && !self.ledger.is_carrier_account(&carrier) {return None;}
        let node=economy.local.get(center)?;
        let rate=node.paid_sector_work(minute)[1].0?;
        let mut o=Offer{day,firm,center:center.into(),station,carrier,shift,install,travel,freight,hours,rate,prices:Vec::new()};
        if economy.public_kwh(center)<o.lots()[0].1 {return None;}
        o.prices=o.lots().into_iter().map(|(g,n)|economy.construction_input_quote(&p.polity,center,g,n))
            .collect::<io::Result<Vec<_>>>().ok()?;
        let total=o.total()?;
        let account=self.ledger.default_account(&o.firm)?;
        let worker=self.ledger.opening_class_account(center,0).ok()?;
        let market=Ledger::market_account_id(&economy.markets()[&p.polity].id);
        let materials=total-rate*hours-freight;
        if self.ledger.has_payment_batch(&o.batch()) || account.account_id!=p.account() || o.carrier==p.account()
            || MAX_AMOUNT-node.receipts_due<materials || self.ledger.room_for_receipt(&market).unwrap_or(MAX_AMOUNT)<materials
            || self.ledger.room_for_receipt(&worker)?<rate*hours
            || self.ledger.room_for_receipt(&o.carrier).unwrap_or(MAX_AMOUNT)<freight
            || account.available-self.ledger.dividend_guard(account.account_id,&o.firm)<total {return None;}
        Some(o)
    }

    pub(super) fn settle_frozen_shipments(&mut self,boundary:GameClock,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()> {
        if boundary.current_date().year<1940 {return Ok(());}
        let today=boundary.current_day();
        let day=today as u32;
        let book=&mut self.technology_v2.freezing;
        book.signed.retain(|_,(d,_)|today-*d<=TERM);
        book.offers.retain(|_,o|today-i64::from(o.day)<=TERM);
        for o in self.technology_v2.freezing.last.values() {
            let center=&o.center;
            let Some(p)=self.macro_economy.local[center].frozen_parcel() else {continue};
            if p.left==0 || p.firm!=o.firm || p.as_of>=today {continue;}
            let chilled=today<p.due || self.freezer_room(center,today)
                && (p.arrived.is_some() || today==p.due && local.get_mut(center).is_some_and(|input|
                    self.macro_economy.unload_freezer(center,&o.station,today,input)));
            self.macro_economy.local.get_mut(center).unwrap().age_frozen(today,chilled);
        }
        let sites:Vec<_>=self.enterprises.industry_daily_batches.iter().filter_map(|(f,n)|{
            if *n<=0 {return None;}
            let p=self.enterprises.lines.get(f).map(|l|&l.plant).or_else(||self.funded_site_base(f))?;
            (p.recipe=="meat_processing").then(||p.clone())
        }).collect();
        for p in &sites {
            let firm=p.firm();
            let Ok(center)=self.credit_center(p) else {continue};
            let Some(input)=local.get_mut(&center) else {continue};
            let Some(o)=self.freezer_offer(day,p,&center,input) else {continue};
            let ready=self.technology_known_by(&p.organization(),TOPIC,today-1)
                && if self.player_directs(&p.organization()) {
                    self.technology_v2.freezing.signed.get(&firm).is_some_and(|&(d,n)|d<today && o.total().unwrap()<=n)
                } else {
                    self.ledger.default_account(&firm).is_some_and(|a|
                        o.total().unwrap()<=(a.available-self.ledger.dividend_guard(a.account_id,&firm))/4)
                };
            let book=&mut self.technology_v2.freezing;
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
            if o.carrier==TRANSPORT_ACCOUNT {ledger.ensure_transport_account()?;}
            self.macro_economy.purchase_construction_inputs(&p.polity,&center,&o.lots(),|prices|{
                if prices!=o.prices.as_slice() {return Err(invalid("速冻设备与电料报价已变"));}
                ledger.with_market_seller(&market,|l|l.batch_payment(&o.batch(),&legs,minute,&BTreeMap::new()))
            })?;
            self.macro_economy.load_freezer(&center,p.district_id,input,o.hours);
            self.macro_economy.local.get_mut(&center).unwrap().freeze_meat(firm.clone(),today,o.travel);
            book.signed.remove(&firm);
            book.offers.remove(&firm);
            if o.install {book.installed.insert(firm.clone(),o.clone());}
            book.last.insert(firm,o);
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn freezing_site(&self,owner:&str)->bool {
        let Some(f)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return false};
        let Some(o)=self.technology_v2.freezing.offers.get(f) else {return false};
        let Some(p)=self.funded_site_base(f) else {return false};
        (0..=TERM).contains(&(self.clock.current_day()-i64::from(o.day)))
            && self.freezer_open(p) && p.organization()==owner
            && self.credit_center(p).ok().as_ref()==Some(&o.center)
            && !self.ledger.disputed(&o.shift)
    }
    pub(in crate::formal_bootstrap) fn freezing_record(&self,owner:&str,day:i64)->bool {
        self.organization(owner).and_then(|o|o.firm.as_deref())
            .and_then(|f|self.technology_v2.freezing.first.get(f))
            .is_some_and(|o|i64::from(o.day)<=day && self.funded_site_base(&o.firm).is_some_and(|p|p.organization()==owner))
    }
    pub(in crate::formal_bootstrap) fn freezing_receipts(&self)->impl Iterator<Item=String>+'_ {
        let b=&self.technology_v2.freezing;
        b.first.values().chain(b.offers.values()).chain(b.installed.values()).chain(b.last.values())
            .flat_map(|o|[o.shift.clone(),o.room(),o.batch()])
            .chain(b.last.values().filter_map(|o|self.macro_economy.local.get(&o.center)?
                .frozen_parcel().filter(|p|p.firm==o.firm).map(|p|p.receipts(&o.center))).flatten())
    }
    fn valid_freezer_offer(&self,f:&str,o:&Offer,paid:bool)->bool {
        let Some(p)=self.funded_site_base(f) else {return false};
        let day=i64::from(o.day);
        let minute=day*MINUTES_PER_DAY;
        if o.firm!=f || o.total().is_none() || day>self.clock.current_day()
            || crate::calendar::date_at_day(day).0<1940 || p.recipe!="meat_processing"
            || self.macro_economy.local.get(&o.center).is_none_or(|n|n.unit!=p.polity)
            || self.transport.network().node_coordinates(&o.station).is_none()
            || !self.ledger.has_payment_batch(&o.room())
            || o.carrier!=TRANSPORT_ACCOUNT && !self.ledger.is_carrier_account(&o.carrier)
            || o.shift!=p.production_payment_reference(minute) || !shift_present(&self.ledger,p,o.day,&o.shift) {return false;}
        if !paid {return true;}
        if !self.technology_known_by(&p.organization(),TOPIC,day-1) || !self.ledger.has_payment_batch(&o.batch()) {return false;}
        let Ok(worker)=self.ledger.opening_class_account(&o.center,0) else {return false};
        let market=Ledger::market_account_id(&self.macro_economy.markets()[&p.polity].id);
        o.rows(&market,&worker).into_iter().all(|(key,to,amount,kind,reference)|
            self.ledger.payment_minute(&key)==Some(minute)
                && self.ledger.has_payment(&key,&p.account(),&to,amount,kind,&reference))
    }
    pub(in crate::formal_bootstrap) fn validate_freezing(&self)->io::Result<()> {
        let b=&self.technology_v2.freezing;
        let now=self.clock.current_day();
        if b.first.iter().chain(&b.offers).any(|(f,o)|b.first.get(f).is_none_or(|i|i.day>o.day)
                || !self.valid_freezer_offer(f,o,false))
            || b.signed.iter().any(|(f,(d,n))|b.first.get(f).is_none_or(|i|i64::from(i.day)>*d)
                || !(0..=TERM).contains(&(now.saturating_sub(*d))) || !(1..=MAX_AMOUNT).contains(n))
            || b.installed.keys().ne(b.last.keys())
            || b.last.iter().any(|(f,o)|{
                let i=&b.installed[f];
                b.first.get(f).is_none_or(|first|first.day>i.day) || !i.install || !self.valid_freezer_offer(f,i,true)
                    || i.day>o.day || i.station!=o.station || i.center!=o.center || (i.day==o.day)!=o.install
                    || !self.valid_freezer_offer(f,o,true)
                    || self.macro_economy.local[&o.center].frozen_parcel().is_none_or(|p|
                        p.dispatched<i64::from(o.day) || p.dispatched==i64::from(o.day) && p.firm!=*f)
            })
            || self.macro_economy.local.iter().any(|(center,node)|node.frozen_parcel().is_some_and(|p|
                b.last.get(&p.firm).is_none_or(|o|o.center!=*center
                    || !p.valid(&o.firm,i64::from(o.day),o.travel,now,center,&self.ledger)))) {
            return Err(invalid("速冻肉原厂班、冷库、运单或家庭领货账不符"));
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn freezing_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        if !out.has(TOPIC) {return;}
        let Some(f)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return};
        let Some(p)=self.funded_site_base(f) else {return};
        let b=&self.technology_v2.freezing;
        if let Some((d,_))=b.signed.get(f) {out.signed(TOPIC,*d,&p.name,"一吨速冻肉");}
        if let Some(o)=b.installed.get(f) {
            out.installed(TOPIC,i64::from(o.day),&p.name,"速冻机、保冷车和零售柜");
            out.used(TOPIC,i64::from(b.last[f].day),&p.name,1000,"千克速冻肉发运");
        }
    }
    pub(in crate::formal_bootstrap) fn freezing_choices(&self,owner:&str)->Vec<(String,String)> {
        let mut rows=Vec::new();
        let Some(f)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return rows};
        if !self.player_directs(owner) {return rows;}
        let b=&self.technology_v2.freezing;
        if let Some(o)=b.last.get(f) {
            if let Some(p)=self.macro_economy.local[&o.center].frozen_parcel().filter(|p|p.firm==f) {
                let state=if p.spoiled {format!("第{}日失冷注销",p.as_of)}
                    else if let Some(at)=p.arrived {format!("第{at}日入柜")}
                    else if p.as_of==p.due {"到站未入柜，封存计损".into()}
                    else if p.left>0 {format!("在途，第{}日到站",p.due)} else {"未能卸货".into()};
                rows.push((String::new(),format!("速冻肉 · {} · {state} · 家庭已购{}千克，余{}千克，损耗{}千克",
                    o.station,p.sold(),p.left,1000-p.sold()-p.left)));
            }
        }
        if let Some((day,_))=b.signed.get(f) {
            rows.push((format!("cancel:{day}"),format!("撤回速冻单 · 有效至第{}日",day+TERM)));
        } else if self.freezing_site(owner) && self.technology_known_by(owner,TOPIC,self.clock.current_day()) {
            let o=&b.offers[f];
            let cost=o.total().unwrap();
            let label=if o.install {"购置速冻机、保冷车和专柜 · "} else {""};
            rows.push((format!("batch:{}:{cost}",o.day),format!("签速冻肉1吨 · {label}{}度电、5千克制冷料、{}工时 · 运往{}约{}日 · 到站冷柜最多七日，断冷整日注销 · 28日限{}",
                o.lots()[0].1,o.hours,o.station,o.travel,self.organization_currency(owner).amount(cost))));
        }
        rows
    }
    pub(in crate::formal_bootstrap) fn sign_freezing(&mut self,owner:&str,key:&str)->io::Result<()> {
        if key.is_empty() || !self.freezing_choices(owner).iter().any(|(k,_)|k==key) {return Err(invalid("速冻单条件已变"));}
        let f=self.organization(owner).unwrap().firm.clone().unwrap();
        let b=&mut self.technology_v2.freezing;
        if key.starts_with("cancel:") {b.signed.remove(&f);}
        else {let cost=b.offers[&f].total().unwrap();b.signed.insert(f,(self.clock.current_day(),cost));}
        Ok(())
    }
}
