use super::*;
use std::collections::BTreeSet;
use crate::formal_bootstrap::technology_v2::tariff_shift_present as shift_present;
#[path="military_alloy.rs"]
mod military;
#[path="alloy/yard.rs"]
mod yard;
#[path="alloy/cutters.rs"]
mod cutters;

// One simulated 100 kg fitting. Coal, pig iron and lumber are the ordinary
// non-steel kit. The last two inputs go into this order's melt only.
const STEEL:i64=99;
const LOTS:[(&str,i64);5]=[("coal",50),("pig_iron",10),("lumber",20),
    ("copper",1),("electricity_service",50)];
const HOURS:i64=5; // four on the furnace and one collecting the order
const TERM:i64=28;
const INSPECTED:[&str;3]=["steelworks.inspected","steelworks.continuous","steelworks.regulated"];

pub(super) struct Repair {
    pub firm:String, pub center:String, pub lines:i64, pub due:i64, pub loss:i64, pub grant:i64,
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Permit { peer:String, signed:i64, limit:i64 }

#[derive(Serialize,Deserialize,Clone)]
#[serde(deny_unknown_fields)]
struct Bid {
    day:u32, center:String, mill:String, buyer:String, output:String, shift:String,
    // Distinct commodity invoices, steel collected at source, hourly rate.
    costs:[i64;5], steel:i64, rate:i64,
}

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct Book {
    signed:BTreeMap<String,Permit>,
    bids:BTreeMap<String,Bid>,
    delivered:BTreeMap<String,Bid>,
    #[serde(skip)]
    field:BTreeMap<(String,crate::administrative::AdminId),military::Lot>,
    #[serde(skip_serializing_if="BTreeMap::is_empty")]
    samples:BTreeMap<String,military::Sample>,
    #[serde(skip_serializing_if="yard::Yard::empty")]
    yard:yard::Yard,
    #[serde(skip_serializing_if="cutters::Cutters::empty")]
    cutters:cutters::Cutters,
}

impl Book {
    pub(in crate::formal_bootstrap) fn empty(&self)->bool {
        self.signed.is_empty() && self.bids.is_empty() && self.delivered.is_empty() && self.samples.is_empty() && self.yard.empty() && self.cutters.empty()
    }
}

impl Bid {
    fn batch(&self)->String {format!("alloy:{}:{}:{}",self.mill,self.buyer,self.day)}
    fn total(&self)->Option<i64> {
        if self.rate<=0 || self.steel<=0 || self.costs.iter().any(|&n|n<=0) {return None;}
        let base=self.costs.iter().try_fold(self.steel,|n,c|n.checked_add(*c))?;
        // One hourly rate for the mill's conversion fee in addition to labour.
        base.checked_add(self.rate.checked_mul(HOURS+1)?).filter(|&n|n<=MAX_AMOUNT)
    }

    fn invoices(&self,market:&str,workers:&str,mill:&str)->Vec<(String,String,i64,&'static str,String)> {
        let batch=self.batch();
        let mut rows:Vec<_>=LOTS.iter().zip(self.costs).map(|(&(g,_),n)|
            (format!("{batch}:{g}"),market.to_owned(),n,"goods",g.to_owned())).collect();
        rows.push((format!("{batch}:steel"),market.into(),self.steel,"goods","steel".into()));
        rows.push((format!("{batch}:melt"),workers.into(),self.rate*4,"wage",batch.clone()));
        rows.push((format!("{batch}:cart"),workers.into(),self.rate,"wage",self.center.clone()));
        rows.push((format!("{batch}:fee"),mill.into(),self.rate,"goods",batch));
        rows
    }
}

fn compatible(m:&IndustrialPlant,b:&IndustrialPlant)->bool {
    m.recipe=="steelworks" && matches!(b.recipe.as_str(),"railway_works"|"arms_factory")
        && m.district_id==b.district_id && m.polity==b.polity
}

impl InitialWorld {
    fn alloy_permission(&self,p:&IndustrialPlant,peer:&str,day:i64,total:i64)->bool {
        !self.player_directs(&p.organization()) || self.technology_v2.alloy.signed.get(&p.firm())
            .is_some_and(|s|s.peer==peer && s.signed<day && day<=s.signed+TERM && total<=s.limit)
    }

    fn mill_bid(&self,day:u32,job:&Repair,m:&IndustrialPlant,inputs:&mut LocalInputs)->Option<Bid> {
        let b=&self.enterprises.lines.get(&job.firm)?.plant;
        let mill=m.firm();
        let center=&job.center;
        let minute=i64::from(day)*MINUTES_PER_DAY;
        if !compatible(m,b) || !INSPECTED.contains(&m.method.as_deref()?.id.as_str())
            || self.enterprises.lines.get(&mill)?.state.operating_id()!=Some(m.method.as_deref()?.id.as_str())
            || self.maintenance_principal(m)?!=(m.organization(),mill.clone())
            || self.credit_center(m).ok()?.as_str()!=center
            || self.org_registry.allocation.stopped(&m.organization(),"production")
            || m.inputs.get("electricity_service").copied().unwrap_or(0)<=0
            || m.outputs.get("steel")?.checked_mul(*self.enterprises.industry_daily_batches.get(&mill)?)?<STEEL
            || *inputs.resources.district_budget(m.district_id)?<HOURS as f64 {return None;}
        let output=m.production_payment_reference(minute);
        if !shift_present(&self.ledger,m,day,&output) {return None;}
        let shift=[b.production_payment_reference(minute),format!("private-wage:{}:{minute}",b.site())]
            .into_iter().find(|s|shift_present(&self.ledger,b,day,s))?;
        let market=&self.macro_economy;
        let node=market.local.get(center)?;
        let rate=node.paid_sector_work(minute)[1].0?;
        let steel=market.steel_at_mill(center,STEEL,HOURS as f64,inputs.hours)?;
        let mut costs=[0;5];
        for (price,(g,n)) in costs.iter_mut().zip(LOTS) {
            *price=market.construction_input_quote(&m.polity,center,g,n).ok()?;
        }
        let bid=Bid{day,center:center.clone(),mill,buyer:job.firm.clone(),output,shift,costs,steel,rate};
        let total=bid.total()?;
        let balance=self.ledger.default_account(&job.firm)?;
        let market_id=Ledger::market_account_id(&market.markets()[&m.polity].id);
        let worker=self.ledger.opening_class_account(center,0).ok()?;
        let materials=total-rate*(HOURS+1);
        let free=balance.available-self.ledger.dividend_guard(balance.account_id,&job.firm);
        if free<total || total>job.grant || self.ledger.factory_limit(balance.account_id,&job.firm,minute)
                <maintenance_bill(market,center,job.lines).max(total)
            || MAX_AMOUNT-node.receipts_due<materials
            || self.ledger.room_for_receipt(&market_id).unwrap_or(MAX_AMOUNT)<materials
            || self.ledger.room_for_receipt(&m.account())?<rate
            || self.ledger.room_for_receipt(&worker)?<rate*HOURS
            || !self.alloy_permission(b,&bid.mill,i64::from(day),total)
            || self.ledger.has_payment_batch(&bid.batch()) {return None;}
        Some(bid)
    }

    fn fill_mill_bid(&mut self,bid:&Bid,inputs:&mut LocalInputs)->io::Result<()> {
        let m=&self.enterprises.lines[&bid.mill].plant;
        let minute=i64::from(bid.day)*MINUTES_PER_DAY;
        let district=inputs.resources.district_budget(m.district_id).unwrap();
        let market=self.macro_economy.markets()[&m.polity].id.clone();
        let worker=self.ledger.opening_class_account(&bid.center,0)?;
        let rows=bid.invoices(&Ledger::market_account_id(&market),&worker,&m.account());
        let from=self.ledger.default_account(&bid.buyer).unwrap().account_id.to_owned();
        let legs:Vec<_>=rows.iter().map(|(id,to,n,kind,r)|PaymentLeg{
            id,from:&from,to,amount:*n,kind,reference:r}).collect();
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&m.polity,&bid.center,&LOTS,|prices|{
            if prices!=bid.costs {return Err(invalid("合金检修件材料报价已变")); }
            ledger.with_market_seller(&market,|l|l.batch_payment(&bid.batch(),&legs,minute,&BTreeMap::new()))
        })?;
        self.macro_economy.take_mill_steel(&bid.center,STEEL,bid.steel);
        *district-=HOURS as f64;
        inputs.hours-=HOURS as f64;
        Ok(())
    }

    pub(super) fn settle_alloy_repairs(&mut self,boundary:GameClock,
        local:&mut BTreeMap<String,LocalInputs>,mut jobs:Vec<Repair>,
        receipts:&mut BTreeMap<String,(i64,i64)>)->io::Result<()> {
        let now=boundary.current_day();
        self.technology_v2.alloy.signed.retain(|_,s|s.signed+TERM>=now);
        if jobs.is_empty() && self.technology_v2.alloy.yard.empty() && self.ocean_motors().next().is_none() {
            return self.settle_fast_shifts(now,local,&mut BTreeSet::new());
        }
        let day=u32::try_from(now).map_err(|_|invalid("合金钢交割日期越界"))?;
        // Competing railway and armament shops share one special melt per
        // working mill per day. More impaired lines get first refusal.
        jobs.sort_by(|a,b|b.loss.cmp(&a.loss).then(b.due.cmp(&a.due)).then(a.firm.cmp(&b.firm)));
        let mut used:BTreeSet<_>=self.technology_v2.alloy.delivered.values()
            .filter(|d|d.day==day).map(|d|d.mill.clone()).chain(self.technology_v2.alloy.yard.reserved(day)).collect();
        let mills:Vec<_>=self.enterprises.industry_daily_batches.keys()
            .filter(|f|self.enterprises.lines.get(*f).is_some_and(|l|l.plant.recipe=="steelworks"))
            .cloned().collect();
        for job in jobs {
            let mut special=0;
            if let Some(inputs)=local.get_mut(&job.center) {
                for mill in &mills {
                    if used.contains(mill) {continue;}
                    let m=&self.enterprises.lines[mill].plant;
                    let Some(bid)=self.mill_bid(day,&job,m,inputs) else {continue;};
                    if !self.technology_known_by(&m.organization(),"alloy_steel",now-1) {
                        // A funded enquiry may sponsor research. It neither
                        // reserves a future batch nor clears today's arrears.
                        if !self.technology_known_by(&m.organization(),"alloy_steel",now)
                            && !self.alloy_study_paid(&m.organization()) {
                            self.technology_v2.alloy.bids.insert(mill.clone(),bid);
                        }
                        continue;
                    }
                    if !self.alloy_permission(m,&job.firm,now,bid.total().unwrap()) {continue;}
                    self.fill_mill_bid(&bid,inputs)?;
                    self.technology_v2.alloy.delivered.insert(job.firm.clone(),bid);
                    self.technology_v2.alloy.signed.remove(&job.firm);
                    used.insert(mill.clone());
                    special=1;
                    break;
                }
            }
            let b=&self.enterprises.lines[&job.firm].plant;
            let spent=if special>0 { self.technology_v2.alloy.delivered[&job.firm].total().unwrap() } else { 0 };
            let grant=job.grant-spent;
            let org=b.organization();
            let session=self.economic_opening.industry_upkeep().then_some((org.as_str(),grant));
            if session.is_some() && special>0 {
                self.macro_economy.apply_alloy_repair(&job.firm,spent);
            }
            let credit=self.technology_v2.spares.bearing_credit(&self.ledger,&job.firm,&job.center,now);
            let lines=affordable_repairs(&self.macro_economy,&job.center,job.lines-special,grant,credit);
            let regular=service_with_bearing(&mut self.technology_v2.spares,&mut self.ledger,&mut self.macro_economy,b,&job.firm,
                &job.center,lines,boundary.snapshot().total_minutes,session)?;
            if session.is_some() && lines==0 {
                self.macro_economy.record_upkeep_cart(&self.ledger,boundary.snapshot().total_minutes,&job.center,
                    &org,&job.firm,&job.firm,0,0,0,0);
            }
            let done=special+regular;
            let wear=self.enterprises.industry_wear.get_mut(&job.firm).unwrap();
            wear.finish_day(true,done);
            if special==1 && wear.overdue_lines==0 {wear.recover();}
            let r=receipts.entry(b.organization()).or_default();
            r.0=r.0.saturating_add(job.due);
            r.1=r.1.saturating_add(done);
            if special==1 {
                let bid=self.technology_v2.alloy.delivered[&job.firm].clone();
                self.compare_alloy_repair(&bid);
            }
        }
        self.settle_yard_orders(now,local,&mills,&mut used)
    }

    pub(in crate::formal_bootstrap) fn alloy_receipts(&self)->impl Iterator<Item=String>+'_ {
        let book=&self.technology_v2.alloy;
        book.bids.values().chain(book.delivered.values())
            .flat_map(|b|[b.output.clone(),b.shift.clone()])
            .chain(book.delivered.values().map(Bid::batch))
            .chain(book.samples.values().flat_map(military::Sample::retained))
            .chain(book.yard.receipts())
            .chain(book.cutters.receipts())
    }

    fn valid_alloy_bid(&self,bid:&Bid,paid:bool)->bool {
        let Some(m)=self.funded_site_base(&bid.mill) else {return false};
        let Some(b)=self.funded_site_base(&bid.buyer) else {return false};
        let day=i64::from(bid.day);
        let minute=day*MINUTES_PER_DAY;
        if day<=0 || day>self.clock.current_day() || !compatible(m,b) || bid.total().is_none()
            || self.macro_economy.local.get(&bid.center).is_none_or(|n|n.unit!=m.polity)
            || self.enterprises.lines.get(&bid.mill).and_then(|l|l.method_on(day))
                .is_none_or(|method|!INSPECTED.contains(&method.id.as_str()))
            || bid.output!=m.production_payment_reference(minute)
            || !shift_present(&self.ledger,m,bid.day,&bid.output)
            || !shift_present(&self.ledger,b,bid.day,&bid.shift) {return false;}
        if !paid {return true;}
        if !self.technology_known_by(&m.organization(),"alloy_steel",day-1)
            || !self.ledger.has_payment_batch(&bid.batch()) {return false;}
        let Ok(worker)=self.ledger.opening_class_account(&bid.center,0) else {return false};
        let market=Ledger::market_account_id(&self.macro_economy.markets()[&m.polity].id);
        bid.invoices(&market,&worker,&m.account()).into_iter().all(|(id,to,n,kind,r)|
            self.ledger.payment_minute(&id)==Some(minute)
                && self.ledger.has_payment(&id,&b.account(),&to,n,kind,&r))
    }

    pub(in crate::formal_bootstrap) fn validate_alloy_orders(&self)->io::Result<()> {
        let book=&self.technology_v2.alloy;
        let mut filled=BTreeSet::new();
        if !self.valid_armory_samples() || book.signed.iter().any(|(f,s)|{
            let Some(p)=self.funded_site_base(f) else {return true};
            let Some(q)=self.funded_site_base(&s.peer) else {return true};
            !(compatible(p,q)||compatible(q,p)) || !(0..=self.clock.current_day()).contains(&s.signed)
                || !(1..=MAX_AMOUNT).contains(&s.limit)
        }) || book.bids.iter().any(|(mill,bid)|mill!=&bid.mill || !self.valid_alloy_bid(bid,false))
            || book.delivered.iter().any(|(buyer,bid)|buyer!=&bid.buyer
                || !filled.insert((&bid.mill,bid.day)) || !self.valid_alloy_bid(bid,true)) {
            return Err(invalid("含铜钢件的订厂、检样班或交割凭据不符"));
        }
        self.validate_yard_orders()
    }

    pub(in crate::formal_bootstrap) fn alloy_study_site(&self,owner:&str)->bool {
        let Some(firm)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return false;};
        let Some(bid)=self.technology_v2.alloy.bids.get(firm) else {return false;};
        let day=self.clock.current_day();
        let Some(line)=self.enterprises.lines.get(firm) else {return false;};
        let Some(b)=self.funded_site_base(&bid.buyer) else {return false;};
        day>=i64::from(bid.day) && day-i64::from(bid.day)<=TERM
            && line.state.operating_id().is_some_and(|id|INSPECTED.contains(&id))
            && line.plant.organization()==owner
            && self.maintenance_principal(&line.plant)==Some((owner.to_owned(),firm.to_owned()))
            && self.maintenance_principal(b)==Some((b.organization(),b.firm()))
            && self.credit_center(&line.plant).ok().as_ref()==Some(&bid.center)
            && self.credit_center(b).ok().as_ref()==Some(&bid.center)
            && !self.org_registry.allocation.stopped(owner,"production")
            && !self.org_registry.allocation.stopped(&b.organization(),"upkeep")
    }

    pub(in crate::formal_bootstrap) fn alloy_study_record(&self,owner:&str,started:i64)->bool {
        self.organization(owner).and_then(|o|o.firm.as_deref())
            .and_then(|f|self.technology_v2.alloy.bids.get(f))
            .is_some_and(|b|self.funded_site_base(&b.mill).is_some_and(|m|m.organization()==owner)
                && (0..=TERM).contains(&(started-i64::from(b.day))))
    }

    // The player can authorize one purchase up to a stated amount or
    // offer one named shop a 28-day slot. Nothing is debited on signature.
    pub(in crate::formal_bootstrap) fn alloy_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        self.fitting_adoption(owner,out);
        self.cutter_adoption(owner,out);
        let Some(firm)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return;};
        let Some(mill)=self.funded_site_base(firm).filter(|m|m.organization()==owner && m.recipe=="steelworks") else {return;};
        for bid in self.technology_v2.alloy.delivered.values().filter(|b|b.mill==firm) {
            if !self.valid_alloy_bid(bid,true) || self.ledger.disputed(&bid.output)
                || self.ledger.disputed(&format!("{}:fee",bid.batch())) {continue;}
            out.used("alloy_steel",i64::from(bid.day),&mill.name,1,"件含铜钢检修件");
        }
    }

    pub(in crate::formal_bootstrap) fn alloy_choices(&self,owner:&str)->Vec<(String,String)> {
        let mut out=self.yard_choices(owner);
        self.cutter_choices(owner,&mut out);
        let Some(f)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return out;};
        let Some(p)=self.funded_site_base(f) else {return out;};
        if p.organization()!=owner || !self.player_directs(owner)
            || !matches!(p.recipe.as_str(),"steelworks"|"arms_factory"|"railway_works") {return out;}
        let now=self.clock.current_day();
        let book=&self.technology_v2.alloy;
        for d in book.delivered.values().filter(|d|d.mill==f || d.buyer==f) {
            let Some(peer)=self.funded_site_base(if d.mill==f {&d.buyer} else {&d.mill}) else {continue};
            out.push((String::new(),format!("第{}日 · {} · 含铜钢检修件已装一条线 · 订单合计 {}",
                d.day,peer.name,self.organization_currency(owner).amount(d.total().unwrap_or_default()))));
        }
        if let Some(s)=book.signed.get(f) {
            let name=self.funded_site_base(&s.peer).map_or(s.peer.as_str(),|q|q.name.as_str());
            out.push((format!("cancel:{}:{}",s.peer,s.signed),
                format!("撤回含铜件授权 · {name} · 至第{}日",s.signed+TERM)));
            return out;
        }
        if self.maintenance_principal(p)!=Some((owner.into(),f.into())) {return out;}
        let selling=p.recipe=="steelworks";
        if selling && !self.technology_known_by(owner,"alloy_steel",now) {return out;}
        let Ok(center)=self.credit_center(p) else {return out;};
        for (other,line) in &self.enterprises.lines {
            let q=&line.plant;
            if !(compatible(p,q)||compatible(q,p)) || self.credit_center(q).ok().as_ref()!=Some(&center)
                || self.maintenance_principal(q)!=Some((q.organization(),other.clone())) {continue;}
            if selling {
                out.push((format!("offer:{now}:{other}"),
                    format!("同意对 {} 供含铜钢件 · 28日 · 每日最多一批",q.name)));
            } else if line.state.operating_id().is_some_and(|id|INSPECTED.contains(&id)) {
                let Some(balance)=self.ledger.default_account(f) else {continue;};
                let free=balance.available-self.ledger.dividend_guard(balance.account_id,f);
                for cap in [free/100,free/10].into_iter().filter(|n|*n>0) {
                    out.push((format!("buy:{now}:{cap}:{other}"),
                        format!("向 {} 订一件含铜件 · 限28日 · 含料工运不超过 {}",q.name,
                            self.organization_currency(owner).amount(cap))));
                }
            }
        }
        out
    }

    pub(in crate::formal_bootstrap) fn sign_alloy_choice(&mut self,owner:&str,key:&str)->io::Result<()> {
        self.ensure_no_incomplete_day()?;
        self.check_leisure()?;
        if key.is_empty() || !self.alloy_choices(owner).iter().any(|(k,_)|k==key) {
            return Err(invalid("含铜件订单、厂权或可用款已变化"));
        }
        if let Some(k)=key.strip_prefix("yard:"){return self.sign_yard(owner,k);}
        if let Some(k)=key.strip_prefix("cut:"){return self.sign_cutters(owner,k);}
        let f=self.organization(owner).unwrap().firm.clone().unwrap();
        let signed=self.clock.current_day();
        let permits=&mut self.technology_v2.alloy.signed;
        if key.starts_with("cancel:") {permits.remove(&f);return Ok(());}
        let (_,rest)=key.split_once(':').unwrap();
        let (_,rest)=rest.split_once(':').unwrap();
        let (limit,peer)=if key.starts_with("buy:") {
            let (n,p)=rest.split_once(':').unwrap();
            (n.parse::<i64>().unwrap(),p)
        } else {(MAX_AMOUNT,rest)};
        permits.insert(f,Permit{peer:peer.into(),signed,limit});
        Ok(())
    }
}
