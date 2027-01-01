//! A single draw against an already delivered treasury grain purchase.
//! The exporter treasury is the prospective lender, not the grain vendor.
use super::*;
use crate::formal_macro::{SettlementMode,Shipment};
use crate::formal_bootstrap::organization_diplomacy::Conflict;
use crate::org_core::{Kind,parliament::{Bill,is_veto}};

const TOPIC:&str="balance_of_payments_coordination";
const TERM:u32=crate::formal_bootstrap::ai::REVIEW_DAYS as u32;
const VALID:i64=3*MINUTES_PER_DAY;
const WINDOW:i64=crate::formal_ledger::WINDOW;

// One disbursed loan per participant until its ordinary debt book closes.
// Rejected/withdrawn offers pin the invoice only through its eligibility window.
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pact {
    cargo:Shipment,
    order:BondOrder,
    asked:Signature,
    closed:bool,
    funded:Option<Signature>,
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Signature {person:String,history:usize,minute:i64}

impl Signature {
    fn valid(&self,w:&InitialWorld,owner:&str)->bool{
        self.minute>=0 && self.minute<=w.clock.snapshot().total_minutes
            && w.held_office_at(owner,&self.person,self.minute,Some(self.history))
            && w.regime_government(owner).is_some_and(|g|g.cabinet_after(self.history).leader.as_ref()==Some(&self.person))
            && w.held_before_retirement(owner,TOPIC,self.minute/MINUTES_PER_DAY)
    }
}

fn key(ticket:u64)->String {format!("settle_relief_{ticket}")}

impl Pact {
    fn concerned(&self,owner:&str)->bool{self.order.investor==owner || self.order.government==owner}
    fn expires(&self)->i64{
        self.asked.minute.saturating_add(VALID).min(self.cargo.carriage.as_ref().map_or(0,|c|c.arrival_minute.saturating_add(WINDOW)))
    }
    fn pending(&self,now:i64)->bool{!self.closed && self.funded.is_none() && now<self.expires()}
}

impl Finance {
    pub(super) fn retain_pacts(&mut self,cutoff:i64,live:&mut crate::formal_ledger::Retention){
        let bonds=&self.bonds;
        self.pacts.retain(|_,p|{
            let r=&p.cargo;
            let c=r.carriage.as_ref().unwrap();
            if p.funded.is_some() {
                if !bonds.contains_key(&p.order.id){return false;}
            }else if c.arrival_minute<cutoff{return false;}
            if let SettlementMode::Relief(t)=r.settlement(){
                live.ids.insert(t.receipt(r,c));
                live.ids.insert(format!("carriage:{}",c.reservation));
                if c.marine_premium_centimes.is_some(){live.ids.insert(format!("marine-premium:{}",r.id));}
                for i in 0..t.duties.len(){live.ids.insert(format!("arrival-duty:{}:{i}",r.id));}
            }
            true
        });
    }
}

impl InitialWorld {
    fn settlement_signer<'a>(&'a self,owner:&str)->Option<&'a str>{
        let row=self.org_registry.reporting_row(owner)?;
        if row.kind()!=Kind::CentralGovernment || row.parent().is_some() || self.fiscal_subject(owner).is_some()
            || !self.diplomatic_mandate(owner) || self.active_opponent(owner).is_some(){return None;}
        let person=self.org_registry.office_person(row.id())?;
        (self.government_signatory(owner,person) && self.personal_signature_available(person)).then_some(person)
    }

    fn settlement_signature(&self,owner:&str,manual:bool)->Option<Signature>{
        let person=self.settlement_signer(owner)?;
        if manual!=(person==self.player) || !manual && self.player_directs(owner){return None;}
        Some(Signature{person:person.into(),history:self.office_history_count(owner)?,minute:self.clock.snapshot().total_minutes})
    }

    fn settlement_receipt(&self,r:&Shipment,owner:&str,at:i64,live:bool)->bool{
        let SettlementMode::Relief(t)=r.settlement() else{return false};
        let Some(c)=&r.carriage else{return false};
        let Some([from,to])=&c.centers else{return false};
        let markets=self.macro_economy.markets();
        let Some((a,b))=markets.get(&r.origin).zip(markets.get(&r.destination)) else{return false};
        if c.arrival_minute<0 || !r.id.strip_prefix("formal_shipment:").and_then(|s|s.parse::<u64>().ok())
                .is_some_and(|n|n>0 && n<self.macro_economy.next_relief_booking())
            || !c.stock_markets.as_ref().is_some_and(|[origin,destination]|
                self.macro_economy.local.get(origin).is_some_and(|m|m.unit==r.origin)
                && self.macro_economy.local.get(destination).is_some_and(|m|m.unit==r.destination))
            || c.reservation==0 || c.held || c.returning || !t.previous.is_empty() || t.custody_since.is_some()
            || t.owner!=owner || r.origin==r.destination || !r.valid_invoice() || r.received_units()<=0.
            || r.dispatch_hour<0 || r.dispatch_hour>=r.arrival_hour || c.arrival_minute>at || at-c.arrival_minute>=WINDOW
            || c.arrival_minute.checked_add(59).map(|m|m/60)!=Some(r.arrival_hour)
            || self.transport.freight_unit(from)!=Some(r.origin.as_str()) || self.transport.freight_unit(to)!=Some(r.destination.as_str())
            || !r.check_payments(c,&self.ledger,&a.id,&b.id)
            || !self.ledger.payment_minute(&format!("carriage:{}",c.reservation)).is_some_and(|m|m<=c.arrival_minute)
            || !live && self.macro_economy.shipment_rows().any(|s|s.id==r.id){return false;}
        if live && (self.ledger.disputed(&t.receipt(r,c)) || self.ledger.disputed(&format!("carriage:{}",c.reservation))
            || self.ledger.disputed(&format!("marine-premium:{}",r.id))){return false;}
        t.duties.iter().enumerate().all(|(i,(gov,q))|{
            let id=format!("arrival-duty:{}:{i}",r.id);
            gov==owner || ((!live || !self.ledger.disputed(&id))
                && self.ledger.has_payment(&id,&t.payer,&format!("account:treasury:{gov}"),*q,"import_duty",&r.destination)
                && self.ledger.payment_minute(&id).is_some_and(|d|(c.arrival_minute..=at).contains(&d)))
        })
    }

    fn settlement_quote(&self,r:&Shipment,study:bool)->Option<BondOrder>{
        let SettlementMode::Relief(t)=r.settlement() else{return None};
        let c=r.carriage.as_ref()?;
        let [from,to]=c.stock_markets.as_ref()?;
        let (_,place,_)=self.relief_endpoint(from,None).ok()?;
        let district=self.administrative_opening.station_district(self.transport.network(),&place)?;
        let lender=self.jurisdiction_controller(district)?;
        let buyer=t.owner.as_str();
        let now=self.clock.snapshot().total_minutes;
        if buyer==lender || !self.controls_relief_store(from,lender) || !self.controls_relief_store(to,buyer)
            || !self.settlement_receipt(r,buyer,now,true)
            || self.bilateral_relation(buyer,lender)?.conflict!=Conflict::Peace
            || self.trade_restrictions(buyer,lender)?.embargo || self.trade_restrictions(lender,buyer)?.embargo
            || self.settlement_signer(buyer)?==self.settlement_signer(lender)?{return None;}
        for g in [buyer,lender] {
            let f=self.fiscal_standing(g)?;
            if self.subject_to_suzerainty(g) || f.under_pressure || f.credit_bp<9500 || self.foreign_subscription_suspended(g)
                || !study && !self.technology_known_by(g,TOPIC,self.clock.current_day()){return None;}
        }
        let a=self.ledger.bond_investor(buyer)?;
        let b=self.ledger.bond_investor(lender)?;
        let free=self.discretionary_cash(buyer);
        let backing=self.discretionary_cash(lender);
        // A purchase larger than one day of the four-week discretionary buffer.
        // Relief itself is capped at 1/4 of a procurement budget of at most
        // half of surplus. Requiring a full week of free cash would exclude it.
        // Cap the draw at the goods bill, 1/4 of repayment room and 1/10 of
        // lender slack, following the war bond investor prudence limit.
        if a.account_id!=format!("account:treasury:{buyer}") || b.account_id!=format!("account:treasury:{lender}")
            || a.denomination!=b.denomination || !study && r.value_centimes<=free/i64::from(TERM){return None;}
        let principal=r.value_centimes.min(free/4).min(backing/10).min(MAX_AMOUNT-a.cash);
        if principal<100{return None;}
        Some(BondOrder{id:key(c.reservation),government:buyer.into(),investor:lender.into(),
            purpose:BondPurpose::Settlement,principal,coupon_bp:self.sovereign_coupon(buyer,principal,TERM,100),period_days:TERM,periods:1})
    }

    fn settlement_rows(&self)->impl Iterator<Item=&Shipment>{
        self.macro_economy.last_arrivals().iter().chain(self.macro_economy.settled_cargo())
            .filter(|r|matches!(r.settlement(),SettlementMode::Relief(_)))
    }

    pub(in crate::formal_bootstrap) fn settlement_site(&self,owner:&str)->bool{
        if crate::calendar::date_at_day(self.clock.current_day()).0<1944 || self.settlement_signer(owner).is_none(){return false;}
        self.settlement_rows().any(|r|self.settlement_quote(r,true).is_some_and(|q|q.government==owner || q.investor==owner))
    }

    fn settlement_available(&self,q:&BondOrder)->bool{
        let now=self.clock.snapshot().total_minutes;
        !self.finance.bonds.contains_key(&q.id) && !self.finance.pacts.values().any(|p|
            p.order.id==q.id || (p.pending(now) || p.funded.is_some()) && (p.concerned(&q.government)||p.concerned(&q.investor)))
    }

    fn settlement_drawable(&self,p:&Pact)->bool{
        let q=&p.order;
        p.pending(self.clock.snapshot().total_minutes)
            && self.settlement_signer(&q.government)==Some(p.asked.person.as_str())
            && self.office_history_count(&q.government)==Some(p.asked.history)
            && self.settlement_quote(&p.cargo,false).is_some_and(|fresh|fresh.government==q.government
                && fresh.investor==q.investor && fresh.principal>=q.principal && fresh.coupon_bp<=q.coupon_bp)
    }

    fn request_settlement(&mut self,r:Shipment,q:BondOrder,manual:bool)->io::Result<bool>{
        let bad=||invalid("公粮结算额度、签字或实付条件已变化");
        let asked=self.settlement_signature(&q.government,manual).ok_or_else(bad)?;
        let ticket=r.carriage.as_ref().ok_or_else(bad)?.reservation;
        if !self.settlement_available(&q) || self.settlement_quote(&r,false).as_ref()!=Some(&q){return Err(bad());}
        let closed=match self.review_budget_bill(&q.government,Bill::Settlement(q.principal)){
            Ok(())=>false,Err(e) if is_veto(&e)=>true,Err(e)=>return Err(e),
        };
        self.finance.pacts.insert(ticket,Pact{cargo:r,order:q,asked,closed,funded:None});
        Ok(!closed)
    }

    fn accept_settlement(&mut self,ticket:u64,manual:bool)->io::Result<bool>{
        let bad=||invalid("结算支持申请已过期或原签署、付款条件失效");
        let p=self.finance.pacts.get(&ticket).ok_or_else(bad)?;
        let q=p.order.clone();
        let signed=self.settlement_signature(&q.investor,manual).ok_or_else(bad)?;
        if !self.settlement_drawable(p){return Err(bad());}
        if let Err(e)=self.review_budget_bill(&q.investor,Bill::Settlement(q.principal)){
            if !is_veto(&e){return Err(e);}
            self.finance.pacts.get_mut(&ticket).unwrap().closed=true;
            return Ok(false);
        }
        self.issue_checked_bond(q)?;
        self.finance.pacts.get_mut(&ticket).unwrap().funded=Some(signed);
        Ok(true)
    }

    pub(in crate::formal_bootstrap) fn review_settlement_pacts(&mut self)->io::Result<()>{
        if crate::calendar::date_at_day(self.clock.current_day()).0<1944{return Ok(());}
        // Only yesterday's requests can be taken by an autonomous counterparty.
        let day=self.clock.current_day();
        let ready:Vec<_>=self.finance.pacts.iter().filter_map(|(&ticket,p)|{
            (p.asked.minute/MINUTES_PER_DAY<day && self.settlement_drawable(p)
                && self.settlement_signature(&p.order.investor,false).is_some()).then_some(ticket)
        }).collect();
        for ticket in ready {self.accept_settlement(ticket,false)?;}
        let mut seen=BTreeSet::new();
        let requests:Vec<_>=self.macro_economy.last_arrivals().iter().filter_map(|r|{
            let SettlementMode::Relief(t)=r.settlement() else{return None};
            if !self.technology_known_by(&t.owner,TOPIC,day)
                || self.settlement_signature(&t.owner,false).is_none(){return None;}
            let q=self.settlement_quote(r,false)?;
            (self.settlement_available(&q) && seen.insert(q.government.clone())).then(||(r.clone(),q))
        }).collect();
        for (r,q) in requests{
            if self.settlement_available(&q){self.request_settlement(r,q,false)?;}
        }
        Ok(())
    }

    pub fn settlement_choices(&self,owner:&str)->Vec<(u64,u8,String)>{
        let now=self.clock.snapshot().total_minutes;
        if self.settlement_signature(owner,true).is_none() || !self.technology_known_by(owner,TOPIC,self.clock.current_day()){
            return vec![];
        }
        let mut out=vec![];
        let terms=|q:&BondOrder,expires:i64|format!("{} → {} · {} 分，{}日一期，息 {} 分，签署截止第 {} 分钟",
            q.investor,q.government,q.principal,TERM,fraction(q.principal,i64::from(q.coupon_bp),BP),expires);
        for (&ticket,p) in &self.finance.pacts{
            if !p.concerned(owner) || !p.pending(now){continue;}
            let detail=terms(&p.order,p.expires());
            if owner==p.order.government {
                out.push((ticket,1,format!("撤回 #{} 公粮短券申请 · {detail}",ticket)));
            }else{
                if self.settlement_drawable(p){out.push((ticket,2,format!("本国库签约并认购 #{ticket} · {detail}")));}
                out.push((ticket,3,format!("拒绝认购 #{ticket} · {detail}")));
            }
        }
        for r in self.settlement_rows().filter(|r|matches!(r.settlement(),SettlementMode::Relief(t) if t.owner==owner)){
            let Some(q)=self.settlement_quote(r,false) else{continue};
            if !self.settlement_available(&q){continue;}
            let c=r.carriage.as_ref().unwrap();
            out.push((c.reservation,0,format!("申请公粮结算短券 #{} · {}",c.reservation,terms(&q,(now+VALID).min(c.arrival_minute+WINDOW)))));
        }
        out
    }

    pub fn sign_settlement_choice(&mut self,owner:&str,ticket:u64,action:u8,label:&str)->io::Result<String>{
        self.ensure_no_incomplete_day()?;
        let bad=||invalid("短券授权、票据或原条件已变化");
        if !self.settlement_choices(owner).iter().any(|(t,a,l)|*t==ticket && *a==action && l==label){return Err(bad());}
        let (approved,text)=match action {
            0=>{
                let r=self.settlement_rows().find(|r|r.carriage.as_ref().is_some_and(|c|c.reservation==ticket))
                    .cloned().ok_or_else(bad)?;
                let q=self.settlement_quote(&r,false).ok_or_else(bad)?;
                (self.request_settlement(r,q,true)?,"已提交对方签署，尚未拨款")
            }
            1|3=>{self.finance.pacts.get_mut(&ticket).ok_or_else(bad)?.closed=true;
                (true,"申请终止，未拨款")}
            2=>(self.accept_settlement(ticket,true)?,"两方预算通过，国库已实付认购，按期还本付息"),
            _=>return Err(bad()),
        };
        Ok((if approved{text}else{"预算未通过，申请终止，未拨款"}).into())
    }

    pub(in crate::formal_bootstrap) fn settlement_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(TOPIC){return;}
        for (&ticket,p) in &self.finance.pacts{
            if !p.concerned(owner){continue;}
            let site=format!("公粮短券 #{ticket}");
            if let Some(s)=&p.funded {
                out.used(TOPIC,s.minute/MINUTES_PER_DAY,site,p.order.principal,
                    if owner==p.order.investor{"分已认购"}else{"分已到账"});
            }else if p.pending(self.clock.snapshot().total_minutes) && owner==p.order.government {
                out.signed(TOPIC,p.asked.minute/MINUTES_PER_DAY,site,"本国已签，未到账");
            }
        }
    }

    pub(super) fn validate_settlement_pacts(&self,book:&Finance)->io::Result<()>{
        let bad=||invalid("跨境公粮结算票据、双边签约或短券流水不符");
        let mut invoices=BTreeSet::new();
        let mut funded=BTreeSet::new();
        let mut participants=BTreeSet::new();
        for (&ticket,p) in &book.pacts{
            let q=&p.order;
            let Some(c)=p.cargo.carriage.as_ref() else{return Err(bad())};
            if c.reservation!=ticket || !invoices.insert(&p.cargo.id)
                || q.id!=key(ticket) || q.period_days!=TERM || q.periods!=1 || q.purpose!=BondPurpose::Settlement
                || q.principal<100 || q.principal>p.cargo.value_centimes || !(100..=10000).contains(&q.coupon_bp)
                || q.government==q.investor || self.political_organization(&q.investor).is_none()
                || !p.asked.valid(self,&q.government)
                || !self.settlement_receipt(&p.cargo,&q.government,p.asked.minute,false){return Err(bad());}
            if (p.pending(self.clock.snapshot().total_minutes) || p.funded.is_some())
                && (!participants.insert(&q.government) || !participants.insert(&q.investor)){return Err(bad());}
            if !self.held_before_retirement(&q.investor,TOPIC,p.asked.minute/MINUTES_PER_DAY){return Err(bad());}
            if c.arrival_minute>=self.clock.snapshot().total_minutes-WINDOW && !self.settlement_rows().any(|r|r==&p.cargo){
                return Err(bad());
            }
            if let Some(s)=&p.funded {
                if p.closed || s.person==p.asked.person || s.minute<p.asked.minute || s.minute-p.asked.minute>=VALID
                    || s.minute-c.arrival_minute>=WINDOW || !s.valid(self,&q.investor)
                    || !self.held_before_retirement(&q.government,TOPIC,s.minute/MINUTES_PER_DAY)
                    || !self.held_office_at(&q.government,&p.asked.person,s.minute,Some(p.asked.history))
                    || !book.bonds.get(&q.id).is_some_and(|b|b.minute==s.minute && b.order==*q){return Err(bad());}
                funded.insert(&q.id);
            }else if book.bonds.contains_key(&q.id){return Err(bad());}
        }
        if book.bonds.iter().any(|(id,b)|(b.order.purpose==BondPurpose::Settlement || id.starts_with("settle_relief_")) && !funded.contains(id)){return Err(bad());}
        Ok(())
    }
}
