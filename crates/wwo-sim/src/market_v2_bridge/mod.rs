//! Atomic day-step for four prefunded market subledgers. The host supplies
//! authenticated service vouchers and scenario policy; it does not mint funds.
//! Consumption closes delivered stock lots in this bridge, never crediting
//! another module with a second copy of the goods.
use super::{maritime_backhaul as sea, market_upkeep as upkeep, military_logistics_bridge as policy, org_market_bridge as org};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

type Balances = BTreeMap<String,u128>;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Day, Overflow, Archive, Upkeep(upkeep::UpkeepError), Contract(org::Error),
    Maritime(sea::Error), Policy(policy::Error), Conservation, ShortInput,
}
type Result<T> = std::result::Result<T,Error>;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Totals {
    pub cash: Balances,
    /// Includes consumed, lost and in-transit physical units.
    pub goods: Balances,
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Lot {
    Contract { buyer: String, good: String },
    Maritime { port: String, buyer: String, good: String },
}
impl Lot {
    fn good(&self) -> &str {
        match self { Self::Contract{good,..}|Self::Maritime{good,..}=>good }
    }
}
pub struct IndustryOrder {
    pub id: String,
    pub inputs: Vec<(Lot,u64)>,
}
#[derive(Default)]
pub struct DayOrder {
    pub maintenance: Option<upkeep::Month>,
    pub voyages: Vec<sea::Round>,
    pub services: Vec<org::ServiceFeeVoucher>,
    pub policy: Vec<(String,policy::Command)>,
    pub industry: Vec<IndustryOrder>,
}

#[derive(Debug, Default)]
pub struct DayReceipt {
    pub maintenance: Option<upkeep::MonthlyResult>,
    pub supply: Vec<org::ContractReceipt>,
    pub blocked_voyages: Vec<String>,
    pub booked: Vec<(String,sea::Quote)>,
    pub arrivals: Vec<sea::Receipt>,
    pub fees: Vec<org::LogisticsFeeReceipt>,
    pub policy: Vec<policy::Receipt>,
    pub industrial_runs: Vec<String>,
    pub short_industry: Vec<String>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    version: u8,
    day: u32,
    upkeep: upkeep::State,
    org: Vec<u8>,
    sea: Vec<u8>,
    policy: Vec<u8>,
    upkeep_currency: String,
    sea_currency: String,
    policy_currency: String,
    policy_accounts: Vec<String>,
    used: Vec<(Lot,u64)>,
    anchor: Totals,
}

pub struct MarketV2Bridge {
    snapshot: Snapshot,
}

fn add(map: &mut Balances, key: &str, amount: u128) -> Result<()> {
    if amount != 0 {
        let entry=map.entry(key.into()).or_default();
        *entry=entry.checked_add(amount).ok_or(Error::Overflow)?;
    }
    Ok(())
}
fn numbers(node: &serde_json::Value) -> Result<impl Iterator<Item=(&str,u64)>> {
    let obj=node.as_object().ok_or(Error::Archive)?;
    let rows=obj.iter().map(|(k,v)| Ok((k.as_str(),v.as_u64().ok_or(Error::Archive)?))).collect::<Result<Vec<_>>>()?;
    Ok(rows.into_iter())
}
fn object(bytes: &[u8]) -> Result<serde_json::Value> {serde_json::from_slice(bytes).map_err(|_|Error::Archive)}
/// Canonical undirected market edge ID used by the abstract scenario mask.
pub fn edge_id(a:&str,b:&str)->String {
    if a<=b {format!("{a}:{b}")} else {format!("{b}:{a}")}
}

impl MarketV2Bridge {
    pub fn new(upkeep:upkeep::State, org:org::OrganizationMarketBridge, sea:sea::State, policy:policy::Bridge, currencies:[String;3]) -> Result<Self> {
        let [upkeep_currency,sea_currency,policy_currency]=currencies;
        let day=org.day();
        if sea.now()!=u64::from(day)*1440 || [&upkeep_currency,&sea_currency,&policy_currency].iter().any(|s|s.is_empty()) {return Err(Error::Day)}
        let policy=policy.save().map_err(Error::Policy)?;
        let policy_book=object(&policy)?;
        let policy_accounts=policy_book["opening"]["accounts"].as_object().ok_or(Error::Archive)?.keys().cloned().collect();
        let mut s=Self{snapshot:Snapshot{version:1,day,upkeep,org:org.save().map_err(Error::Contract)?,sea:sea.save().map_err(Error::Maritime)?,policy,upkeep_currency,sea_currency,policy_currency,policy_accounts,used:vec![],anchor:Totals::default()}};
        s.snapshot.anchor=s.totals()?;
        Ok(s)
    }
    pub fn day(&self)->u32{self.snapshot.day}
    pub fn save(&self)->Result<Vec<u8>>{serde_json::to_vec(&self.snapshot).map_err(|_|Error::Archive)}
    pub fn restore(bytes:&[u8])->Result<Self> {
        let snapshot:Snapshot=serde_json::from_slice(bytes).map_err(|_|Error::Archive)?;
        let s=Self{snapshot};
        if s.snapshot.version!=1 || s.save()?!=bytes || s.totals()?!=s.snapshot.anchor {return Err(Error::Archive)}
        Ok(s)
    }
    pub fn totals(&self)->Result<Totals>{
        let s=&self.snapshot;
        let mut t=Totals::default();
        for v in s.upkeep.ledger().cash.values(){add(&mut t.cash,&s.upkeep_currency,(*v).into())?;}
        for lots in s.upkeep.ledger().supply.values(){for (g,v) in lots{add(&mut t.goods,g,v.available.into())?;}}
        for (g,v) in &s.upkeep.ledger().consumed{add(&mut t.goods,g,(*v).into())?;}
        let o=object(&s.org)?;
        for b in o["books"].as_object().ok_or(Error::Archive)?.values(){
            for (c,v) in numbers(&b["cash"])?{add(&mut t.cash,c,v.into())?;}
            for (g,v) in numbers(&b["stock"])?{add(&mut t.goods,g,v.into())?;}
        }
        let org=org::OrganizationMarketBridge::restore(&s.org).map_err(Error::Contract)?;
        let sea=sea::State::restore(&s.sea).map_err(Error::Maritime)?;
        if org.day()!=s.day || sea.now()!=u64::from(s.day)*1440{return Err(Error::Day)}
        let a=sea.totals();
        add(&mut t.cash,&s.sea_currency,a.money)?;
        for(g,v) in a.goods{add(&mut t.goods,&g,v)?;}
        let p=policy::Bridge::restore(&s.policy).map_err(Error::Policy)?;
        let policy_archive=object(&s.policy)?;
        let expected:Vec<_>=policy_archive["opening"]["accounts"].as_object().ok_or(Error::Archive)?.keys().cloned().collect();
        if s.policy_accounts!=expected || s.used.windows(2).any(|w|w[0].0>=w[1].0){return Err(Error::Archive)}
        for name in &s.policy_accounts{
            let a=p.account(name).ok_or(Error::Archive)?;
            add(&mut t.cash,&s.policy_currency,a.cash.into())?;
            for(g,v) in &a.stock{add(&mut t.goods,g,(*v).into())?;}
        }
        for (lot,n) in &s.used{
            if *n==0 || !org::standard_commodities().contains(lot.good()) || *n>stock(&org,&sea,lot){return Err(Error::Conservation)}
        }
        Ok(t)
    }

    pub fn step(&mut self,day:u32,orders:DayOrder)->Result<DayReceipt>{
        if self.day().checked_add(1)!=Some(day){return Err(Error::Day)}
        let mut next=Self{snapshot:self.snapshot.clone()};
        let s=&mut next.snapshot;
        let mut r=DayReceipt::default();
        let mut org=org::OrganizationMarketBridge::restore(&s.org).map_err(Error::Contract)?;
        let mut sea=sea::State::restore(&s.sea).map_err(Error::Maritime)?;
        let mut policy=policy::Bridge::restore(&s.policy).map_err(Error::Policy)?;
        if let Some(month)=orders.maintenance{r.maintenance=Some(s.upkeep.settle_month(month).map_err(Error::Upkeep)?);}
        r.supply=org.open_day(day).map_err(Error::Contract)?;
        // Apply trusted policy before new voyages so closures are same-day.
        for (id,command) in orders.policy{r.policy.push(policy.apply(&id,command).map_err(Error::Policy)?);}
        r.arrivals=sea.advance_to(u64::from(day)*1440).map_err(Error::Maritime)?;
        for round in orders.voyages{
            let q=sea.quote(&round).map_err(Error::Maritime)?;
            if [&q.outbound,&q.backhaul].iter().any(|leg|leg.ports.windows(2).any(|edge|policy.edge_capacity(&edge_id(&edge[0],&edge[1]),leg.slots)<leg.slots)){
                r.blocked_voyages.push(round.id); continue
            }
            let id=round.id.clone();
            r.booked.push((id,sea.book(round).map_err(Error::Maritime)?));
        }
        for voucher in orders.services{
            let id=voucher.id.clone();
            org.record_fee(voucher).map_err(Error::Contract)?;
            let (fee,paid)=org.pay_fee(&id).map_err(Error::Contract)?;
            if paid{r.fees.push(fee);}
        }
        let mut used:BTreeMap<_,_>=s.used.iter().cloned().collect();
        for job in orders.industry{
            if job.id.is_empty() || job.inputs.is_empty(){return Err(Error::ShortInput)}
            let mut debit=used.clone();
            for(lot,n)in job.inputs{
                if n==0 || !org::standard_commodities().contains(lot.good()){return Err(Error::ShortInput)}
                let v=debit.entry(lot).or_insert(0);
                *v=v.checked_add(n).ok_or(Error::Overflow)?;
            }
            if debit.iter().any(|(lot,n)| *n>stock(&org,&sea,lot)) {r.short_industry.push(job.id)} else {
                used=debit;
                r.industrial_runs.push(job.id);
            }
        }
        s.used=used.into_iter().collect(); s.day=day;
        s.org=org.save().map_err(Error::Contract)?;s.sea=sea.save().map_err(Error::Maritime)?;s.policy=policy.save().map_err(Error::Policy)?;
        if next.totals()?!=next.snapshot.anchor{return Err(Error::Conservation)}
        *self=next; Ok(r)
    }
    pub fn available(&self,lot:&Lot)->Result<u64>{
        let s=&self.snapshot;
        let org=org::OrganizationMarketBridge::restore(&s.org).map_err(Error::Contract)?;
        let sea=sea::State::restore(&s.sea).map_err(Error::Maritime)?;
        let used=s.used.binary_search_by(|(k,_)|k.cmp(lot)).ok().map_or(0,|i|s.used[i].1);
        stock(&org,&sea,lot).checked_sub(used).ok_or(Error::Conservation)
    }
}
fn stock(org:&org::OrganizationMarketBridge,sea:&sea::State,lot:&Lot)->u64{
    match lot{
        Lot::Contract{buyer,good}=>org.books(buyer).map_or(0,|a|a.stock(good)),
        Lot::Maritime{port,buyer,good}=>sea.stock(port,buyer,good),
    }
}

#[cfg(test)]
mod tests;
