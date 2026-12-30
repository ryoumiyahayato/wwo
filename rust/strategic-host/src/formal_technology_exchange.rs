//! A local workshop may compare delivered equipment, buy technical drawings,
//! or learn from arriving tradespeople. Only its own settled manufacturing
//! shifts can validate the method. No additional goods or labor are booked here.
use super::{countries, invalid, GameClock, HostTechnology, InitialWorld, MINUTES_PER_DAY};
use crate::{formal_enterprise::IndustrialPlant, formal_macro::SettlementMode, formal_ledger::Ledger};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

#[derive(Clone,Copy,Debug,Eq,PartialEq,Ord,PartialOrd,Serialize,Deserialize)]
enum Trade { Machine, Railway }
impl Trade {
    fn line(p: &IndustrialPlant) -> Option<Self> {
        match p.recipe.as_str() {
            "machine_works" => Some(Self::Machine), "railway_works" => Some(Self::Railway), _ => None,
        }
    }
    fn cargo(g: &str) -> Option<Self> {
        match g { "machinery" => Some(Self::Machine), "railway_equipment" => Some(Self::Railway), _ => None }
    }
    fn tech(self) -> &'static str { match self { Self::Machine => "machine_tools", Self::Railway => "steam_railway" } }
    fn good(self) -> &'static str { match self { Self::Machine => "machinery", Self::Railway => "railway_equipment" } }
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Workshop {
    // A present workshop must identify an actual trade; the enum has no legacy default.
    trade: Trade,
    #[serde(default)] sample: bool,
    #[serde(default)] independent: bool,
    #[serde(default)] school_supervised: bool,
    #[serde(default)] demonstration: bool,
    #[serde(default,skip_serializing_if="Option::is_none")] license: Option<License>,
    #[serde(default,skip_serializing_if="std::ops::Not::not")] calibrated_exhibit: bool,
    #[serde(default)] shift_days: u8,
    #[serde(default,skip_serializing_if="Option::is_none")] verified: Option<u32>,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct License {
    #[serde(deserialize_with = "crate::formal_save::record_field::id")]
    grantor: String,
    #[serde(deserialize_with = "crate::formal_save::record_field::id")]
    payer: String,
    #[serde(deserialize_with = "crate::formal_save::record_field::id")]
    payee: String,
    #[serde(deserialize_with = "crate::formal_save::record_field::principal")]
    centimes: i64,
    #[serde(deserialize_with = "crate::formal_save::record_field::minute")]
    at: i64,
}
impl Workshop {
    fn new(trade: Trade) -> Self {
        Self { trade,sample:false,independent:false,school_supervised:false,demonstration:false,license:None,calibrated_exhibit:false,shift_days:0,verified:None }
    }
    // A sample requires a separate comparison shift. Licensed drawings
    // replace layout reconstruction; an instructor replaces setup rehearsal.
    // In every case a local paid manufacturing acceptance shift is mandatory.
    fn required(&self) -> u8 { 1 + u8::from(!self.sample && self.license.is_none() && !self.demonstration) + u8::from(self.license.is_none() && !(self.calibrated_exhibit && self.demonstration)) + u8::from(!self.demonstration && !(self.calibrated_exhibit && self.license.is_some())) }
}

impl HostTechnology {
    pub(in crate::formal_bootstrap) fn workshop_verified(&self,org:&str,tech:&str,day:i64)->bool{
        self.workshops.get(org).is_some_and(|w|w.trade.tech()==tech && w.verified.is_some_and(|d|i64::from(d)<=day))
    }
}

impl InitialWorld {
    fn operating_workshop(&self, org:&str)->Option<&IndustrialPlant>{
        let firm=format!("firm:{}",org.strip_prefix("organization:")?);
        let p=&self.enterprises.lines.get(&firm)?.plant;
        (p.organization()==org).then_some(p)
    }
    pub(in crate::formal_bootstrap) fn shop_process_matches(&self,org:&str,tech:&str)->bool{
        self.operating_workshop(org).and_then(Trade::line).is_some_and(|t|t.tech()==tech)
    }
    pub(in crate::formal_bootstrap) fn open_shop_project(&mut self,org:&str,tech:&str)->bool{
        let Some(t)=self.operating_workshop(org).and_then(Trade::line).filter(|t|t.tech()==tech) else{return false};
        let shop=self.technology_v2.workshops.entry(org.to_owned()).or_insert_with(||Workshop::new(t));
        shop.independent=true;shop.school_supervised=false;
        true
    }
    pub(super) fn exchange_government(&self, org:&str)->Option<&str>{
        let p=self.operating_workshop(org)?;
        let d=self.administration().get(p.district_id)?;
        (!d.contested).then_some(d.controlling_government_org_id.as_deref()).flatten()
    }

    fn exchange_supplier(&self, org: &str, country: &str, t: Trade, day: i64) -> bool {
        self.technology_v2.state.blueprints().remembers_at(org, country,t.tech())
            || self.exchange_verified_on(org,t.tech(),day)
            || self.technology_known_by(org,t.tech(),day)
    }
    pub(in crate::formal_bootstrap) fn exchange_verified_on(&self, org: &str, tech: &str, day: i64) -> bool {
        self.technology_v2.workshop_verified(org,tech,day)
    }
    pub(in crate::formal_bootstrap) fn validate_exchange_workshops(&self) -> io::Result<()> {
        let now=self.clock.snapshot().total_minutes;
        if self.technology_v2.license_offers.iter().any(|id| self.operating_workshop(id).and_then(Trade::line).is_none()){
            return Err(invalid("工艺许可挂牌记录无效。"));
        }
        for (id,w) in &self.technology_v2.workshops {
            if self.operating_workshop(id).and_then(Trade::line)!=Some(w.trade) || id.len()>512 || !(w.independent || w.sample || w.demonstration || w.license.is_some())
                || w.calibrated_exhibit && !w.sample || w.shift_days>4 || w.verified.is_some_and(|d| i64::from(d)>self.clock.current_day())
                || w.verified.is_some() && w.shift_days<w.required() || w.verified.is_none() && w.shift_days>=4
                || w.license.as_ref().is_some_and(|l| l.grantor==*id || !l.grantor.starts_with("organization:")
                    || self.operating_workshop(&l.grantor).and_then(Trade::line)!=Some(w.trade)
                    || self.operating_workshop(id).and_then(|p|self.ledger.default_account(&p.firm())).is_none_or(|a|a.account_id!=l.payer)
                    || self.operating_workshop(&l.grantor).and_then(|p|self.ledger.default_account(&p.firm())).is_none_or(|a|a.account_id!=l.payee)
                    || l.grantor.len()>512 || l.centimes<=0 || !(0..=now).contains(&l.at) || {
                        let r=format!("patent:{}:{id}",w.trade.tech()); let receipt=format!("{r}:grant");
                        !self.ledger.has_payment(&receipt,&l.payer,&l.payee,l.centimes,"service_fee",&r)
                            || self.ledger.payment_minute(&receipt)!=Some(l.at)
                    }) {
                return Err(invalid("工艺许可或车间验证记录无效。"));
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn workshop_license_receipts(&self) -> impl Iterator<Item=String> + '_ {
        self.technology_v2.workshops.iter().filter(|(_,w)|w.license.is_some())
            .map(|(id,w)|format!("patent:{}:{id}:grant",w.trade.tech())).chain(self.exhibition_receipts())
    }

    fn exchange_plants(&self) -> BTreeMap<(String, Trade),Vec<(String,String)>> {
        let mut map=BTreeMap::new();
        let Some(book)=&self.administrative_market_book else {return map};
        for (firm,line) in &self.enterprises.lines {
            let p=&line.plant;
            let Some(t)=Trade::line(p) else {continue};
            if self.enterprises.construction.removed(firm) {continue;}
            let Some(center)=self.macro_economy.markets().get(&p.polity)
                .and_then(|m|book.plant_market(p,&m.id)) else {continue};
            map.entry((center.to_owned(),t)).or_insert_with(Vec::new)
                .push((p.organization(),p.polity.clone()));
        }
        map
    }

    pub(super) fn receive_exchange_equipment(&mut self, boundary:GameClock)->io::Result<()> {
        let minute=boundary.snapshot().total_minutes;
        // No shipment row, no scan of the enterprise register.
        let mut lots=Vec::new();
        for s in self.macro_economy.last_arrivals() {
            let Some(t)=Trade::cargo(&s.commodity) else {continue};
            let Some(c)=&s.carriage else {continue};
            let Some(domestic_from)=self.macro_economy.markets().get(&s.origin) else {continue};
            let (from,to)=c.stock_markets.as_ref().map(|[a,b]|(a.clone(),b.clone()))
                .unwrap_or_else(||(domestic_from.id.clone(),self.macro_economy.receiving_market(s)));
            if !c.locally_made_equipment || s.origin==s.destination || c.returning || c.held || c.fare_centimes<=0 ||
                c.arrival_minute<=minute-MINUTES_PER_DAY || c.arrival_minute>minute ||
                s.value_centimes<=0 || s.received_units()<1.0 || c.import_duties.is_none() {continue;}
            let (payer,seller,contract)=match &c.settlement {
                SettlementMode::DirectAllocation | SettlementMode::Relief(_)=>continue,
                SettlementMode::OpenMarket=>{
                    let Some(a)=self.macro_economy.markets().get(&s.origin) else {continue};
                    let Some(b)=self.macro_economy.markets().get(&s.destination) else {continue};
                    (Ledger::market_account_id(&b.id),Ledger::market_account_id(&a.id),None)
                }
                SettlementMode::InternalReference(terms)=>(terms.buyer.account.clone(),terms.seller.account.clone(),
                    Some((terms.seller.org.as_str().to_owned(),terms.buyer.org.as_str().to_owned()))),
            };
            if self.ledger.has_payment(&format!("goods:{}",s.id),&payer,&seller,s.value_centimes,"goods",&s.id) {
                let freight_paid=self.ledger.has_payment(&format!("carriage:{}",c.reservation),&payer,
                    crate::formal_ledger::TRANSPORT_ACCOUNT,c.fare_centimes,"freight",&s.id);
                lots.push((t,from,to,s.origin.clone(),s.destination.clone(),contract,
                    freight_paid.then(||(s.id.clone(),c.reservation,s.dispatch_hour,c.fare_centimes,payer))));
            }
        }
        if lots.is_empty(){return Ok(())}
        let lines=self.exchange_plants();
        for (t,from,to,origin,dest,contract,freight) in lots {
            let Some(sellers)=lines.get(&(from,t)) else {continue};
            let Some(buyers)=lines.get(&(to,t)) else {continue};
            let Some(exporter)=sellers.iter().find(|(id,polity)| *polity==origin &&
                contract.as_ref().is_none_or(|(seller,_)| id==seller) &&
                self.exchange_supplier(id,polity,t,boundary.current_day())) else {continue};
            // Public market goods convey a comparison opportunity, not a license.
            // A private contract is visible only to the two actual parties.
            let eligible=|(id,polity): &(String,String)| *polity==dest &&
                contract.as_ref().is_none_or(|(_,buyer)| id==buyer) &&
                self.exchange_government(&exporter.0).zip(self.exchange_government(id)).is_some_and(|(a,b)|a!=b) &&
                !self.exchange_supplier(id,polity,t,boundary.current_day());
            let mut buyers=buyers.iter().filter(|p|eligible(p));
            let workshop=buyers.clone().find(|(id,_)|self.technology_v2.workshops.get(id).is_none_or(|w|!w.sample));
            if let (Some((shop,_)),Some((id,carriage,hour,fare,payer)))=(workshop.or_else(||buyers.next()),freight) {
                self.register_delivered_exhibit(&exporter.0,shop,id,carriage,hour,fare,payer,minute);
            }
            let Some((org,_))=workshop else{continue};
            self.technology_v2.workshops.entry(org.clone()).or_insert_with(||Workshop::new(t)).sample=true;
            // An existing private supplier may license a funded buyer's active
            // adoption project. No treaty, market or government pays its bill.
            if contract.is_some() && self.research_progress(org).is_some_and(|p|p.technology==t.tech()) {
                let fee=i64::from(self.technologies()[t.tech()].research_days);
                let _paid=self.settle_workshop_license(&exporter.0,org,t,fee,minute)?;
            }
        }
        Ok(())
    }

    fn settle_workshop_license(&mut self,seller:&str,buyer:&str,t:Trade,fee:i64,minute:i64)->io::Result<bool>{
        if !self.technology_v2.license_offers.contains(seller) ||
            self.finance.private_credit.active_operator(buyer)!=Some(buyer) ||
            self.finance.private_credit.active_operator(seller)!=Some(seller) ||
            !self.exchange_government(seller).zip(self.exchange_government(buyer)).is_some_and(|(a,b)|a!=b) ||
            fee<=0 || self.technology_v2.workshops.get(buyer).is_some_and(|w| w.license.is_some()||w.verified.is_some()) {
            return Ok(false);
        }
        let Some(firm)=self.organization(buyer).and_then(|o|o.firm.as_deref()) else {return Ok(false)};
        let Some(line)=self.enterprises.lines.get(firm).filter(|l|Trade::line(&l.plant)==Some(t)) else {return Ok(false)};
        let b=&line.plant;
        let Some(s)=self.organization(seller) else {return Ok(false)};
        if b.polity==s.unit || !self.exchange_supplier(seller,&s.unit,t,self.clock.current_day()) ||
            self.exchange_supplier(buyer,&b.polity,t,self.clock.current_day()){return Ok(false)}
        let Some(from)=self.ledger.default_account(firm).filter(|a|a.account_id==b.account() && a.available>=fee) else {return Ok(false)};
        let Some(to)=s.firm.as_deref().and_then(|f|self.ledger.default_account(f))
            .filter(|a|s.account.as_deref()==Some(a.account_id)) else {return Ok(false)};
        if from.account_id==to.account_id || from.denomination!=to.denomination {return Ok(false);}
        let (from,to)=(from.account_id.to_owned(),to.account_id.to_owned());
        let reference=format!("patent:{}:{buyer}",t.tech());
        self.ledger.transfer(&format!("{reference}:grant"),&from,&to,fee,minute,"service_fee",&reference)?;
        self.technology_v2.workshops.entry(buyer.to_owned()).or_insert_with(||Workshop::new(t)).license=
            Some(License{grantor:seller.to_owned(),payer:from,payee:to,centimes:fee,at:minute});
        Ok(true)
    }

    /// Listing is a grantor decision, independent of selling any equipment.
    /// Revocation withdraws future offers, never an existing paid grant.
    pub fn list_workshop_patent(&mut self,grantor:&str,listed:bool)->io::Result<bool>{
        if !self.player_controls_research(grantor) || self.finance.private_credit.active_operator(grantor)!=Some(grantor){
            return Err(invalid("无权代表该厂签发工艺许可。"));
        }
        if !listed{return Ok(self.technology_v2.license_offers.remove(grantor))}
        let Some(p)=self.operating_workshop(grantor) else{return Ok(false)};
        let Some(t)=Trade::line(p) else{return Ok(false)};
        if !self.exchange_supplier(grantor,&p.polity,t,self.clock.current_day()){return Ok(false)}
        Ok(self.technology_v2.license_offers.insert(grantor.to_owned()))
    }

    /// A registered shop may purchase the owner's workshop drawings at the
    /// published process fee (one centime per catalogue study day). The grant
    /// stays with this shop and never itself certifies production.
    pub fn purchase_workshop_license(&mut self,buyer:&str,grantor:&str,tech:&str)->io::Result<bool>{
        let t=match tech {"machine_tools"=>Trade::Machine,"steam_railway"=>Trade::Railway,_=>return Ok(false)};
        if !self.player_controls_research(buyer) {return Err(invalid("无权代表该厂购买工艺许可。"));}
        let fee=i64::from(self.technologies()[tech].research_days);
        self.settle_workshop_license(grantor,buyer,t,fee,self.clock.snapshot().total_minutes)
    }

    pub(in crate::formal_bootstrap) fn receive_workshop_technicians(&mut self,from:&str,to:&str){
        let lines=self.exchange_plants();
        let day=self.clock.current_day();
        for t in [Trade::Machine, Trade::Railway] {
            let Some(origins)=lines.get(&(from.to_owned(),t)) else {continue};
            let Some(targets)=lines.get(&(to.to_owned(),t)) else {continue};
            let target=targets.iter().find(|(id,country)|!self.exchange_supplier(id,country,t,day)
                && self.technology_v2.workshops.get(id).is_none_or(|w|!w.demonstration) &&
                origins.iter().any(|(src,nation)|nation!=country && self.exchange_government(src).zip(self.exchange_government(id)).is_some_and(|(a,b)|a!=b) && self.exchange_supplier(src,nation,t,day)));
            if let Some((id,_))=target{
                self.technology_v2.workshops.entry(id.clone()).or_insert_with(||Workshop::new(t)).demonstration=true;
                // One arriving crew visits one workshop; no multi-industry grants.
                break;
            }
        }
    }

    pub(super) fn verify_exchange_shifts(&mut self,day:u32){
        // A world-close retry must not allocate a used mentor to a different
        // firm. Old saves have only the parent close watermark.
        if self.technology_v2.last_closed_day.is_some_and(|d| d >= day)
            || self.technology_v2.last_workshop_shift_day.is_some_and(|d| d >= day) { return; }
        // Engineer credentials and salaried technician headcounts are not
        // disjoint cohorts. Keep one shared usage count for each labor pool.
        let mut mentors=BTreeMap::<String,(u64,u64,u64)>::new();
        let ids=countries(&self.sources).map(|(i,s)|(s.to_owned(),i)).collect::<BTreeMap<_,_>>();
        for (firm,&count) in &self.enterprises.industry_daily_batches {
            if count<=0 {continue;}
            let Some(p)=self.enterprises.lines.get(firm).map(|l|&l.plant) else {continue};
            let Some(t)=Trade::line(p) else {continue};
            if !p.outputs.get(t.good()).is_some_and(|q|*q>0) ||
                !p.inputs.get("steel").is_some_and(|q|*q>0) || !p.method.as_ref().is_some_and(|m|m.hours_per_worker>0 &&
                    m.labor.iter().any(|l|l.workers>0 && l.occupation_id=="skilled_worker")) {continue;}
            let org=p.organization();
            let existing=self.technology_v2.workshops.get(&org);
            if existing.is_some_and(|w|w.verified.is_some() || w.trade!=t)
                || self.enterprises.industry_staffed_positions.get(firm).copied().unwrap_or(0)<2 {
                continue;
            }
            let pool=&p.labor_pool;
            let (school,trained,used)=mentors.entry(pool.clone()).or_insert_with(|| {
                let residents=self.population.resident_pool(pool).unwrap_or(0);
                let salaried=self.population.market_classes(pool,residents)[2];
                let school_claims=self.population.industrial_school_claims(pool,i64::from(day));
                let away=self.migration_reserved_at(pool).saturating_add(school_claims);
                (self.population.school_qualifications(pool)[1].saturating_sub(away),
                    self.population.workforce_technicians(pool,salaried).min(salaried).saturating_sub(away),0)
            });
            // A delivered sample or drawings shorten the necessary trials, not
            // the staffing requirement. An actual visiting demonstration lets
            // a currently resident trained technician supervise follow-up work.
            let available=if existing.is_some_and(|w|w.demonstration) {
                (*school).max(*trained)
            } else { *school };
            if *used>=available {continue;}
            *used+=1;
            let w=self.technology_v2.workshops.entry(org).or_insert_with(|| {
                let mut w=Workshop::new(t); w.independent=true; w.school_supervised=true; w
            });
            w.shift_days=w.shift_days.saturating_add(1);
            if w.shift_days>=w.required() {
                w.verified=Some(day);
                if let Some(&country)=ids.get(&p.polity) {
                    self.technology_v2.state.attest_local_practice(crate::tech_v2::diffusion::Site{
                        country,locality:p.district_id.index() as u32},t.tech());
                }
            }
        }
        self.technology_v2.last_workshop_shift_day=Some(day);
    }
}

impl InitialWorld {
    pub(super) fn certify_exhibition_sample(&mut self, shop: &str) {
        if let Some(w)=self.technology_v2.workshops.get_mut(shop) {
            if w.sample && w.verified.is_none() { w.calibrated_exhibit=true; }
        }
    }
}
