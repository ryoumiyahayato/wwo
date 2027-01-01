//! A factory may argue about a real local import. No warehouse transaction
//! is attributed to a particular consumer without a named purchase order.
use super::*;
use crate::{formal_clock::MINUTES_PER_DAY,formal_macro::SettlementMode};
use crate::formal_bootstrap::market_party::OrgId;

const TOPIC:&str="trade_protection";
// First comparison, then two complete four-week intervals (the trial's 56 days).
const OBSERVATIONS:usize=3;
#[derive(Default,serde::Serialize,serde::Deserialize)]
pub(in crate::formal_bootstrap) struct Tariffs(BTreeMap<String,Vec<Comparison>>);

#[derive(serde::Serialize,serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Comparison {
    day:u32, center:String, government:String, duty:usize, wage:String,
    cargo:crate::formal_macro::Shipment, market:Pressure,
}

#[derive(serde::Serialize,serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Pressure {produced:f64,unmet:f64,inventory:f64,demanded:f64,orders:f64}
impl Pressure {
    fn assessment(&self,output:i64,input:i64,named:bool)->(bool,bool) {
        // The working buffer for two orders is not an unsold overhang.
        (output>0 && self.produced>0. && self.unmet<=0.
            && self.inventory>(2.*self.orders.max(self.demanded)).max(output as f64/1000.),
         input>0 && (named || self.unmet>0. || self.produced<self.demanded && self.inventory<self.demanded))
    }
}

impl Tariffs {
    pub(in crate::formal_bootstrap) fn empty(&self)->bool {self.0.is_empty()}
    pub(in crate::formal_bootstrap) fn observation(&self,owner:&str)->Option<(usize,u32)> {
        let v=self.0.get(owner)?;
        Some((v.len(),v.last()?.day))
    }
    pub(in crate::formal_bootstrap) fn mastered(&self,owner:&str,id:&str,day:i64)->bool {
        id==TOPIC && self.observation(owner).is_some_and(|(n,d)|n==OBSERVATIONS && i64::from(d)<=day)
    }
    pub(in crate::formal_bootstrap) fn pending(&self,owner:&str,id:&str,day:i64)->bool {
        id==TOPIC && self.observation(owner).is_some_and(|(n,d)|n+1==OBSERVATIONS && day-i64::from(d)<REVIEW_DAYS)
    }
    pub(in crate::formal_bootstrap) fn receipts(&self)->impl Iterator<Item=String>+'_ {
        self.0.values().flatten().flat_map(|s|{
            let id=&s.cargo.id;
            [Some(s.wage.clone()),Some(format!("arrival-duty:{id}:{}",s.duty)),Some(format!("goods:{id}")),
                s.cargo.carriage.as_ref().map(|c|format!("carriage:{}",c.reservation)),
                s.cargo.carriage.as_ref().and_then(|c|c.marine_premium_centimes.map(|_|format!("marine-premium:{id}")))]
                .into_iter().flatten()
        })
    }
}
#[derive(Default)]
struct Petition {
    protect:bool,
    oppose:bool,
    dependent:bool, sample:Option<Comparison>,
}

impl InitialWorld {
    fn tariff_case(&self,firm:&str,collect:bool)->Option<(String,Petition)> {
        let p=&self.enterprises.lines.get(firm)?.plant;
        let owner=p.organization();
        if !self.enterprises.industry_daily_batches.get(firm).is_some_and(|&n|n>0)
            || !self.organization_operating(&owner) || !self.paid_commercial_shift(p) {return None;}
        let district=self.administration().get(p.district_id)?;
        let government=self.fiscal_district_owner(p.district_id)?;
        if district.contested || district.controlling_government_org_id.as_deref()!=Some(government)
            || self.elected_revenue(&OrgId::new(government).ok()?).is_none() {return None;}
        let center=self.credit_center(p).ok()?;
        let node=self.macro_economy.local.get(&center)?;
        if self.administrative_market_book()?.districts.get(&p.district_id)?.0!=center
            || node.unit!=p.polity {return None;}
        let now=self.clock.snapshot().total_minutes;
        let mut case=Petition::default();
        for shipment in self.macro_economy.local_customs_arrivals(&center) {
            let good=shipment.commodity.as_str();
            let output=p.outputs.get(good).copied().unwrap_or(0);
            let input=p.inputs.get(good).copied().unwrap_or(0);
            if output<=0 && input<=0 || shipment.destination!=p.polity {continue;}
            let Some(c)=&shipment.carriage else {continue};
            let Some((index,(_,amount)))=c.import_duties.as_ref().and_then(|v|v.iter().enumerate()
                .find(|(_, (payee,n))|payee==government && *n>0)) else {continue};
            let receipt=format!("arrival-duty:{}:{index}",shipment.id);
            let Some(payer)=shipment.settlement().payer(&self.macro_economy.markets()[&p.polity].id) else {continue};
            if c.arrival_minute<=now-REVIEW_DAYS*MINUTES_PER_DAY || c.arrival_minute>now
                || !self.ledger.payment_minute(&receipt).is_some_and(|m|(c.arrival_minute..=now).contains(&m))
                || self.ledger.disputed(&receipt) || self.ledger.disputed(&format!("goods:{}",shipment.id))
                || self.ledger.disputed(&format!("carriage:{}",c.reservation))
                || !self.ledger.has_payment(&receipt,&payer,&format!("account:treasury:{government}"),
                    *amount,"import_duty",&p.polity) {continue;}
            let Some(stock)=node.goods.get(good) else {continue};
            let (sales,open)=self.macro_economy.commissioned_orders(&center,good);
            let market=Pressure{produced:stock.produced,unmet:stock.unmet,inventory:stock.inventory,
                demanded:stock.demanded,orders:sales+open};
            let named=matches!(shipment.settlement(),SettlementMode::InternalReference(t)
                if t.buyer.org.as_str()==owner && t.buyer.firm==firm);
            let (protect,dependent)=market.assessment(output,input,named);
            case.protect|=protect;
            case.dependent|=dependent;
            case.oppose|=input>0 && (case.dependent || node.input_orders.get(good).is_some_and(|&n|n>stock.produced));
            if collect && (protect || dependent) {
                let day=u32::try_from(self.clock.current_day()).ok()?;
                if self.technology_v2.tariffs.0.get(&owner).is_some_and(|v|
                    v.iter().any(|r|r.cargo.id==shipment.id || r.center!=center || r.cargo.commodity!=good)) {continue;}
                let s=Comparison{day,center:center.clone(),government:government.into(),duty:index,
                    wage:format!("private-wage:{}:{}",p.site(),i64::from(day)*MINUTES_PER_DAY),
                    cargo:shipment.clone(),market};
                if self.valid_tariff_comparison(&owner,firm,&s) {
                    case.sample=Some(s);
                    break;
                }
            }
        }
        (case.protect || case.oppose).then(||(government.to_owned(),case))
    }

    pub(in crate::formal_bootstrap) fn trade_protection_site(&self,owner:&str)->bool {
        self.organization(owner).and_then(|org|org.firm.as_deref())
            .filter(|firm|self.enterprises.lines.get(*firm).is_some_and(|line|line.plant.organization()==owner))
            .and_then(|firm|self.tariff_case(firm,false)).is_some()
    }

    // Once per staggered budget group. The import levy is common to the
    // jurisdiction, so a dependency at a second local works can block a rise.
    pub(super) fn tariff_requests(&self,units:&[String])->BTreeMap<String,i8> {
        let mut cases=BTreeMap::<String,Petition>::new();
        let day=self.clock.current_day();
        if !self.technology.research.keys().chain(self.technology_v2.tariffs.0.keys()).any(|o|self.technology_known_by(o,"trade_protection",day-1)) {
            return BTreeMap::new();
        }
        for firm in self.enterprises.industry_daily_batches.keys() {
            let Some(line)=self.enterprises.lines.get(firm) else {continue};
            if !units.contains(&line.plant.polity) {continue;}
            let Some((gov,case))=self.tariff_case(firm,false) else {continue};
            let owner=line.plant.organization();
            let row=cases.entry(gov).or_default();
            row.dependent|=case.dependent;
            if self.player_directs(&owner) || !self.technology_known_by(&owner,"trade_protection",day-1) {continue;}
            row.protect|=case.protect;
            row.oppose|=case.oppose;
        }
        cases.into_iter().map(|(gov,r)|{
            let step=if r.oppose {-1} else if r.protect && !r.dependent {1} else {0};
            (gov,step)
        }).collect()
    }
}

impl InitialWorld {
    pub(super) fn review_tariff_learning(&mut self,owner:&str,day:i64) {
        let Some(firm)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return};
        if self.enterprises.stopped.contains(firm) || self.org_registry.allocation.stopped(owner,"production")
            || !self.enterprises.industry_daily_batches.contains_key(firm)
            || self.technology_v2.tariffs.observation(owner).is_some_and(|(n,d)|
                n>=OBSERVATIONS || day-i64::from(d)<REVIEW_DAYS)
            || self.research_committed_from(owner,TOPIC).is_some() || self.technology_known_by(owner,TOPIC,day) {return;}
        if let Some(s)=self.tariff_case(firm,true).and_then(|(_,case)|case.sample) {
            self.technology_v2.tariffs.0.entry(owner.into()).or_default().push(s);
        }
    }

    fn valid_tariff_comparison(&self,owner:&str,firm:&str,s:&Comparison)->bool {
        let day=i64::from(s.day);
        if day<=0 || day>self.clock.current_day() {return false;}
        let Some(line)=self.enterprises.lines.get(firm) else {return false};
        let p=&line.plant;
        let Some(method)=line.method_on(day) else {return false};
        let now=day*MINUTES_PER_DAY;
        let topic=&self.technologies()[TOPIC];
        if p.organization()!=owner || p.firm()!=firm || line.state.key()!=p.site()
            || i64::from(topic.available_from)>crate::calendar::date_at_day(day).0
            || !topic.prerequisites.iter().all(|k|self.technology_known_by(owner,k,day-1))
            || s.wage!=format!("private-wage:{}:{now}",p.site())
            || !crate::formal_bootstrap::technology_v2::tariff_shift_present(&self.ledger,p,s.day,&s.wage) {return false;}
        let r=&s.cargo;
        let Some(c)=&r.carriage else {return false};
        let markets=self.macro_economy.markets();
        let Some((from,to))=markets.get(&r.origin).zip(markets.get(&r.destination)) else {return false};
        let Some((gov,amount))=c.import_duties.as_ref().and_then(|v|v.get(s.duty)) else {return false};
        let Some(payer)=r.settlement().payer(&to.id) else {return false};
        let receipt=format!("arrival-duty:{}:{}",r.id,s.duty);
        if r.origin==r.destination || r.destination!=p.polity || c.held || c.returning
            || !matches!(r.settlement(),SettlementMode::OpenMarket|SettlementMode::InternalReference(_))
            || r.dispatch_hour<0 || r.dispatch_hour>=r.arrival_hour || r.value_centimes<=0
            || c.arrival_minute<=now-REVIEW_DAYS*MINUTES_PER_DAY || c.arrival_minute>now
            || (c.arrival_minute+59)/60!=r.arrival_hour || !r.units.is_finite() || r.received_units()<=0.
            || c.stock_markets.as_ref().map(|v|v[1].clone()).or_else(||c.centers.as_ref()
                .map(|v|format!("market:center:{}",v[1]))).as_ref()!=Some(&s.center)
            || gov!=&s.government || *amount<=0 || *amount>r.value_centimes
            || !r.valid_invoice() || !r.check_payments(c,&self.ledger,&from.id,&to.id)
            || !self.ledger.payment_minute(&format!("goods:{}",r.id)).is_some_and(|m|m/60==r.dispatch_hour)
            || !self.ledger.payment_minute(&receipt).is_some_and(|m|(c.arrival_minute..=now).contains(&m))
            || !self.ledger.has_payment(&receipt,&payer,&format!("account:treasury:{gov}"),*amount,"import_duty",&p.polity)
            {return false;}
        let m=&s.market;
        if ![m.produced,m.unmet,m.inventory,m.demanded,m.orders].iter().all(|n|n.is_finite() && *n>=0.) {return false;}
        let recipe=method.batch(p.batch_scale());
        let named=matches!(r.settlement(),SettlementMode::InternalReference(t)
            if t.buyer.org.as_str()==owner && t.buyer.firm==firm);
        let (surplus,dependency)=m.assessment(i64::from(*recipe.outputs_milli.get(&r.commodity).unwrap_or(&0)),
            i64::from(*recipe.inputs_milli.get(&r.commodity).unwrap_or(&0)),named);
        surplus || dependency
    }

    pub(in crate::formal_bootstrap) fn validate_tariff_studies(&self)->io::Result<()> {
        for (owner,rows) in &self.technology_v2.tariffs.0 {
            let bad=||invalid("invalid factory customs observations");
            let firm=self.organization(owner).and_then(|o|o.firm.as_deref()).ok_or_else(bad)?;
            let paid=self.research_committed_from(owner,TOPIC);
            if rows.is_empty() || rows.len()>OBSERVATIONS || rows.len()==OBSERVATIONS && paid.is_some()
                || rows.windows(2).any(|w|i64::from(w[1].day)-i64::from(w[0].day)<REVIEW_DAYS
                    || w[1].center!=w[0].center || w[1].cargo.commodity!=w[0].cargo.commodity) {return Err(bad());}
            let mut used=BTreeSet::new();
            for s in rows {
                if !used.insert(&s.cargo.id) || paid.is_some_and(|d|d<i64::from(s.day))
                    || !self.valid_tariff_comparison(owner,firm,s)
                    || self.technology_known_by(owner,TOPIC,i64::from(s.day)-1)
                    || self.macro_economy.local_customs_arrivals(&s.center).any(|r|r.id==s.cargo.id && r!=&s.cargo)
                    {return Err(bad());}
            }
        }
        Ok(())
    }
}
